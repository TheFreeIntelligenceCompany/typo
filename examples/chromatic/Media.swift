import AVFoundation
import CoreImage
import CoreImage.CIFilterBuiltins
import Foundation

// Convert the QR directly to cartridge tiles. No image or link is saved.
func qrTiles(_ url: String) -> Data? {
    let filter = CIFilter.qrCodeGenerator()
    filter.message = Data(url.utf8)
    filter.correctionLevel = "M"
    guard let output = filter.outputImage else { return nil }
    let n = Int(output.extent.width)
    // Keep at least four white modules on every side, with no interpolation.
    guard n > 0, n <= 40 else { return nil }
    let inset = (96 - n * 2) / 2
    // Core Image on macOS 15 rejects bitmap rows that are not 4-byte
    // aligned. The QR width is odd, so pad the stride, not the image.
    let rowBytes = (n + 3) & ~3
    var monochrome = [UInt8](repeating: 255, count: rowBytes * n)
    let context = CIContext(options: [.useSoftwareRenderer: true])
    context.render(output, toBitmap: &monochrome, rowBytes: rowBytes, bounds: output.extent,
                   format: .L8, colorSpace: CGColorSpaceCreateDeviceGray())
    guard monochrome.contains(where: { $0 < 128 }) else { return nil }
    var data = Data(count: 12 * 12 * 8)
    for y in 0 ..< n * 2 {
        for x in 0 ..< n * 2 where monochrome[(y / 2) * rowBytes + x / 2] < 128 {
            let u = x + inset, v = y + inset
            let byte = (v / 8 * 12 + u / 8) * 8 + v % 8
            data[byte] |= 128 >> (u % 8)
        }
    }
    return data
}

// These two public links use exactly the same rendering path as Web Connect.
func policyCode(_ page: String) -> [String: String] {
    guard page == "terms" || page == "privacy",
          let pixels = qrTiles("https://freepi.ai/" + page) else {
        return ["type": "error", "text": "Cannot display QR. Visit freepi.ai/terms or freepi.ai/privacy."]
    }
    return ["type": page, "tiles": pixels.base64EncodedString()]
}

// Inherit an open WAV as stdin, so its path can be removed immediately.
// The main thread starts/cancels the process. Only the reader waits for it.
final class Transcription {
    enum Failure: Error { case quiet }
    private let process = Process()
    private let output = Pipe()

    init(_ wav: URL, executable: URL, model: URL) throws {
        // Skip empty taps and effectively silent input before decoding. The
        // recorder produces at most 30 seconds of mono 16 kHz samples.
        let file = try AVAudioFile(forReading: wav)
        guard file.length >= 3200, file.length <= 31 * 16000,
              let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat,
                                           frameCapacity: AVAudioFrameCount(file.length))
        else { throw Failure.quiet }
        try file.read(into: buffer)
        guard let samples = buffer.floatChannelData?[0],
              (0 ..< Int(buffer.frameLength)).contains(where: { abs(samples[$0]) > 0.001 })
        else { throw Failure.quiet }

        let input = try FileHandle(forReadingFrom: wav)
        defer { try? input.close() }
        process.executableURL = executable
        process.arguments = ["-m", model.path, "-f", "-", "-otxt", "-of", "-", "-nt", "-np", "-sns", "-ng"]
        process.standardInput = input
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        process.environment = ["PATH": "/usr/bin:/bin"]
        try process.run()
    }

    func cancel() {
        if process.isRunning { process.terminate() }
    }

    func result() throws -> [String: String] {
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else { throw CocoaError(.fileReadUnknown) }
        let text = String(decoding: data, as: UTF8.self).split(whereSeparator: \.isWhitespace)
            .joined(separator: " ")
        guard !text.isEmpty, text != "[BLANK_AUDIO]" else {
            return ["type": "error", "text": "No speech heard. Try again."]
        }
        return ["type": "dictated", "text": text]
    }
}

final class Microphone: NSObject, AVAudioRecorderDelegate {
    private var recorder: AVAudioRecorder?
    private var transcription: Transcription?
    private var generation = 0
    private let resources: URL
    private let respond: ([String: Any]) -> Void

    init(resources: URL, respond: @escaping ([String: Any]) -> Void) {
        self.resources = resources
        self.respond = respond
    }

    func start() {
        cancel()
        let id = generation
        AVCaptureDevice.requestAccess(for: .audio) { [weak self] allowed in
            DispatchQueue.main.async {
                guard let self, self.generation == id else { return }
                guard allowed else {
                    self.error("Enable Microphone in Mac Privacy & Security, or use B to type.")
                    return
                }
                do {
                    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
                    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false,
                                                            attributes: [.posixPermissions: 0o700])
                    let wav = folder.appendingPathComponent("speech.wav")
                    do {
                        let rec = try AVAudioRecorder(url: wav, settings: [
                            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 16000,
                            AVNumberOfChannelsKey: 1, AVLinearPCMBitDepthKey: 16,
                            AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false
                        ])
                        rec.delegate = self
                        guard rec.record(forDuration: 30) else { throw CocoaError(.fileWriteUnknown) }
                        self.recorder = rec
                        self.respond(["type": "listening"])
                    } catch {
                        try? FileManager.default.removeItem(at: folder)
                        throw error
                    }
                } catch {
                    self.error("Cannot start Mac microphone. Check Sound input or type with B.")
                }
            }
        }
    }

    func stop() {
        recorder?.stop()
    }

    func cancel() {
        generation += 1
        transcription?.cancel()
        transcription = nil
        if let rec = recorder {
            rec.delegate = nil
            rec.stop()
            try? FileManager.default.removeItem(at: rec.url.deletingLastPathComponent())
            recorder = nil
        }
    }

    private func error(_ text: String) {
        respond(["type": "error", "text": text])
    }

    func audioRecorderEncodeErrorDidOccur(_ recorder: AVAudioRecorder, error: Error?) {
        guard recorder === self.recorder else { return }
        cancel()
        self.error("Recording failed. Check your Mac microphone.")
    }

    func audioRecorderDidFinishRecording(_ recorder: AVAudioRecorder, successfully ok: Bool) {
        guard recorder === self.recorder else { return }
        let wav = recorder.url
        defer { try? FileManager.default.removeItem(at: wav.deletingLastPathComponent()) }
        self.recorder = nil
        guard ok else {
            error("Recording stopped. Please try again.")
            return
        }
        let job: Transcription
        do {
            job = try Transcription(wav,
                executable: resources.deletingLastPathComponent().appendingPathComponent("MacOS/whisper-cli"),
                model: resources.appendingPathComponent("ggml-base.en-q5_1.bin"))
        } catch Transcription.Failure.quiet {
            self.error("No speech heard. Check Sound input and try again.")
            return
        } catch {
            self.error("Cannot start Whisper. Try typing with B.")
            return
        }
        transcription = job
        respond(["type": "processing"])
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let event = try? job.result()
            DispatchQueue.main.async {
                guard let self, self.transcription === job else { return }
                self.transcription = nil
                guard let event else { self.error("Whisper failed. Try typing with B."); return }
                self.respond(event)
            }
        }
    }
}

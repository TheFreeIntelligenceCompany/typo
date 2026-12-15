import Foundation

// One login, one Typo process, one empty workspace. Neither the real HOME,
// environment credentials nor a terminal are inherited by the worker.
final class Session {
    private let child = Process()
    private let input = Pipe()
    private let output = Pipe()
    private let cleanup = DispatchGroup()
    private let folder = FileManager.default.temporaryDirectory.resolvingSymlinksInPath()
        .appendingPathComponent("typo-chromatic-" + UUID().uuidString)

    func start(executable: URL, _ deliver: @escaping ([String: Any]) -> Void) throws {
        // A late click after a disconnect must produce a recoverable write
        // error instead of delivering SIGPIPE to the app.
        guard fcntl(input.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1) != -1 else {
            throw CocoaError(.fileWriteUnknown)
        }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        child.currentDirectoryURL = folder
        child.executableURL = executable
        // The provider can spill large request bodies to TMPDIR. Include
        // them in the same cleanup even when a user terminates the worker.
        child.environment = ["PATH": "/usr/bin:/bin", "HOME": folder.path, "TMPDIR": folder.path,
                             "TYPO_AGENT_DIR": folder.path, "FREEPI_NO_GRAVITY_PIXEL": "1"]
        child.standardInput = input
        child.standardOutput = output
        child.standardError = FileHandle.nullDevice
        do { try child.run() } catch {
            try? FileManager.default.removeItem(at: folder)
            throw error
        }
        cleanup.enter()
        DispatchQueue.global(qos: .userInitiated).async { [self] in
            defer { cleanup.leave() }
            var pending = Data()
            let stream = output.fileHandleForReading
            var finished = false
            while true {
                let chunk = stream.availableData
                if chunk.isEmpty { break }
                pending.append(chunk)
                while let end = pending.firstIndex(of: 10) {
                    let line = pending.prefix(upTo: end)
                    pending.removeSubrange(...end)
                    guard var event = (try? JSONSerialization.jsonObject(with: line)) as? [String: Any],
                          let type = event["type"] as? String else { continue }
                    if type == "qr" {
                        guard let url = event.removeValue(forKey: "url") as? String,
                              let pixels = qrTiles(url) else {
                            DispatchQueue.main.async { deliver(["type": "offline", "text": "Invalid QR. Retry sign-in."]) }
                            DispatchQueue.main.async { self.stop() }
                            finished = true
                            break
                        }
                        event["tiles"] = pixels.base64EncodedString()
                    }
                    let message = event
                    DispatchQueue.main.async { deliver(message) }
                    if type == "offline" { finished = true }
                }
                if finished { break }
            }
            child.waitUntilExit()
            try? FileManager.default.removeItem(at: folder)
            if !finished {
                DispatchQueue.main.async { deliver(["type": "offline", "text": "FreePi disconnected. Sign in again."]) }
            }
        }
    }

    func send(_ command: [String: Any]) throws {
        var data = try JSONSerialization.data(withJSONObject: command)
        data.append(10)
        try input.fileHandleForWriting.write(contentsOf: data)
    }

    func stop() {
        try? input.fileHandleForWriting.close()
        if child.isRunning { child.terminate() }
        // The reader reaps the process and removes the empty workspace. Give
        // it time to finish on application quit without hanging the window.
        _ = cleanup.wait(timeout: .now() + 2)
    }
}

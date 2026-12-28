// Studio check using a real audio recording and a public, non-session URL.
import Foundation

@main
struct VerifyMedia {
    static func main() throws {
        let args = CommandLine.arguments
        if args.count == 3 && args[1] == "session" {
            // Launch the exact Rust child from the packaged app, with the same
            // private directory and pipes as a login. Never consent or log in.
            let worker = Session()
            var reply: [String: Any]?
            try worker.start(executable: URL(fileURLWithPath: args[2])) { reply = $0 }
            defer { worker.stop() }
            try worker.send(["op": "close"])
            let deadline = Date().addingTimeInterval(10)
            while reply == nil && Date() < deadline {
                RunLoop.main.run(until: Date().addingTimeInterval(0.05))
            }
            guard reply?["type"] as? String == "offline",
                  reply?["text"] as? String == "Review FreePi terms first." else {
                let reason = reply?["text"] as? String ?? "No response on the private pipe."
                FileHandle.standardError.write(Data("Worker check failed: \(reason)\n".utf8))
                exit(1)
            }
            print("The packaged worker accepted its private workspace and refused missing consent.")
            return
        }
        if args.count == 2 && ["terms", "privacy"].contains(args[1]) {
            FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: policyCode(args[1])))
            return
        }
        if args.count == 2 && args[1] == "qr" {
            let link = String(decoding: FileHandle.standardInput.readDataToEndOfFile(), as: UTF8.self)
            guard let tiles = qrTiles(link) else { throw CocoaError(.coderInvalidValue) }
            FileHandle.standardOutput.write(tiles)
            return
        }
        guard args.count == 4 else { throw CocoaError(.fileReadInvalidFileName) }
        let urls = args.dropFirst().map { URL(fileURLWithPath: $0) }
        // Repeat the recorder's lifetime with a private copy of the real speech.
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".wav")
        try FileManager.default.copyItem(at: urls[0], to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        let job = try Transcription(file, executable: urls[1], model: urls[2])
        try FileManager.default.removeItem(at: file)
        let event = try job.result()
        guard event["type"] == "dictated", event["text"]?.lowercased().contains("your country") == true
        else { throw CocoaError(.coderInvalidValue) }
        FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: event))
    }
}

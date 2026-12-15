import AppKit
import WebKit

@main
final class App: NSObject, NSApplicationDelegate, WKScriptMessageHandler, WKNavigationDelegate {
    private let resources = Bundle.main.resourceURL!
    private lazy var index = resources.appendingPathComponent("ui/index.html")
    private var window: NSWindow!
    private var web: WKWebView!
    private var session: Session?
    private lazy var mic = Microphone(resources: resources) { [weak self] event in self?.publish(event) }

    static func main() {
        let application = NSApplication.shared
        let delegate = App()
        application.setActivationPolicy(.regular)
        application.delegate = delegate
        withExtendedLifetime(delegate) { application.run() }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        // AppKit's responder chain supports standard paste and system dictation
        // in the editable WebKit text area, including Stream for Mac.
        let menu = NSMenu()
        let app = menu.addItem(withTitle: "Typo", action: nil, keyEquivalent: "")
        app.submenu = NSMenu()
        app.submenu?.addItem(withTitle: "Quit Typo Chromatic", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        let edit = menu.addItem(withTitle: "Edit", action: nil, keyEquivalent: "")
        edit.submenu = NSMenu(title: "Edit")
        for (title, action, key) in [("Undo", "undo:", "z"), ("Cut", "cut:", "x"), ("Copy", "copy:", "c"),
                                     ("Paste", "paste:", "v"), ("Select All", "selectAll:", "a")] {
            edit.submenu?.addItem(withTitle: title, action: Selector(action), keyEquivalent: key)
        }
        NSApp.mainMenu = menu
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.userContentController.add(self, name: "typo")
        let height = min(700, (NSScreen.main?.visibleFrame.height ?? 740) - 42)
        let bounds = NSRect(x: 0, y: 0, width: 560, height: height)
        web = WKWebView(frame: bounds, configuration: config)
        web.navigationDelegate = self
        window = NSWindow(contentRect: bounds, styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
        window.title = "Typo Chromatic"
        window.isReleasedWhenClosed = false
        window.contentMinSize = NSSize(width: 366, height: 500)
        window.contentMaxSize = NSSize(width: 560, height: 1100)
        window.contentView = web
        window.center()
        web.loadFileURL(index, allowingReadAccessTo: index.deletingLastPathComponent())
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    // WebKit can canonicalize /var and /private/var, and it drops the
    // original URL's relative base. Compare the resolved local file.
    private func isInterface(_ url: URL?) -> Bool {
        guard let url, url.isFileURL, url.host == nil || url.host == "" else { return false }
        return url.resolvingSymlinksInPath().path == index.resolvingSymlinksInPath().path
    }

    private func loadFailure() {
        let label = NSTextField(wrappingLabelWithString: "Could not load the bundled emulator. Reopen the original Typo Chromatic app.")
        label.frame = NSRect(x: 32, y: 120, width: 300, height: 90)
        window.contentView?.addSubview(label)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        loadFailure()
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        loadFailure()
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let allowed = action.targetFrame?.isMainFrame == true && isInterface(action.request.url)
        if !allowed && webView.url == nil { loadFailure() }
        decisionHandler(allowed ? .allow : .cancel)
    }

    private func publish(_ event: [String: Any]) {
        web.callAsyncJavaScript("window.bridgeEvent(message)", arguments: ["message": event],
                                in: nil, in: .page, completionHandler: nil)
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame, message.webView === web, isInterface(web.url),
              let command = message.body as? [String: Any], let op = command["op"] as? String else { return }
        do {
            switch op {
            case "terms", "privacy": publish(policyCode(op))
            case "record": mic.start()
            case "stop": mic.stop()
            case "cancelAudio": mic.cancel()
            case "close": disconnect()
            case "connect":
                disconnect()
                let worker = Session()
                session = worker
                let executable = resources.deletingLastPathComponent().appendingPathComponent("MacOS/typo-host")
                try worker.start(executable: executable) { [weak self, weak worker] event in
                    guard let self, let worker, self.session === worker else { return }
                    if event["type"] as? String == "offline" { self.session = nil }
                    self.publish(event)
                }
                try worker.send(command)
            case "ask", "shown":
                guard let session else { throw CocoaError(.fileNoSuchFile) }
                try session.send(command)
            default: break
            }
        } catch {
            disconnect()
            publish(["type": "offline", "text": "Cannot start Typo. Reopen the app."])
        }
    }

    private func disconnect() {
        let worker = session
        session = nil
        worker?.stop()
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        mic.cancel()
        disconnect()
        webView.reload()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
    func applicationWillTerminate(_ notification: Notification) {
        mic.cancel()
        disconnect()
    }
}

// The Mac app: a window around `sarissio app`, which talks to the server over SSH.
// Settings are two defaults, `server` and `sshKey`; `--args -server user@host` overrides them.
import AppKit
import WebKit

final class AppDelegate: NSObject, NSApplicationDelegate, WKUIDelegate, WKNavigationDelegate, WKDownloadDelegate {
    private var window: NSWindow!
    private var web: WKWebView!
    private var helper: Process?
    private var port: UInt16 = 0
    private let defaults = UserDefaults.standard

    private var dataFolder: URL {
        if let folder = ProcessInfo.processInfo.environment["SARISSIO_DATA"] { return URL(fileURLWithPath: folder) }
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".local/share/sarissio/app")
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        buildMenu()
        let config = WKWebViewConfiguration()
        web = WKWebView(frame: .zero, configuration: config)
        web.uiDelegate = self
        web.navigationDelegate = self
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        window.title = "Sarissio"
        window.contentView = web
        window.center()
        window.setFrameAutosaveName("Sarissio")
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        if (defaults.string(forKey: "server") ?? "").isEmpty { changeServer(nil) } else { connect() }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    func applicationWillTerminate(_ notification: Notification) { stopHelper() }

    // MARK: the server

    @objc func changeServer(_ sender: Any?) {
        let server = NSTextField(string: defaults.string(forKey: "server") ?? "")
        server.placeholderString = "user@server"
        let key = NSTextField(string: defaults.string(forKey: "sshKey") ?? "")
        key.placeholderString = "SSH key file (optional), e.g. ~/.ssh/id_ed25519"
        let fields = NSStackView(views: [server, key])
        fields.orientation = .vertical
        fields.frame = NSRect(x: 0, y: 0, width: 340, height: 56)
        for field in [server, key] { field.widthAnchor.constraint(equalToConstant: 340).isActive = true }
        let alert = NSAlert()
        alert.messageText = "Which server runs your models?"
        alert.informativeText = "The app connects to it over SSH, with a key that needs no password prompt."
        alert.accessoryView = fields
        alert.addButton(withTitle: "Connect")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = server
        guard alert.runModal() == .alertFirstButtonReturn else {
            if helper == nil { NSApp.terminate(nil) }
            return
        }
        let host = server.stringValue.trimmingCharacters(in: .whitespaces)
        // A leading dash would be read by ssh as an option.
        if host.isEmpty || host.hasPrefix("-") || host.contains(" ") { return changeServer(nil) }
        defaults.set(host, forKey: "server")
        defaults.set(key.stringValue.trimmingCharacters(in: .whitespaces), forKey: "sshKey")
        connect()
    }

    private func connect() {
        stopHelper()
        let host = defaults.string(forKey: "server") ?? ""
        let key = ((defaults.string(forKey: "sshKey") ?? "") as NSString).expandingTildeInPath
        show("Connecting to \(host)…")
        DispatchQueue.global().async {
            let problem = Self.trySSH(host: host, key: key)
            DispatchQueue.main.async {
                if let problem { return self.fail("Cannot connect to \(host)", "\(problem)\n\nOpen Terminal and run  ssh \(host)  once, to accept the server's key and check that no password is asked.") }
                self.startHelper(host: host, key: key)
            }
        }
    }

    /// The same connection the helper will make, tried first so that the reason for a failure can be shown.
    private static func trySSH(host: String, key: String) -> String? {
        if host.hasPrefix("-") { return "That is not a server name." }
        let ssh = Process()
        ssh.executableURL = URL(fileURLWithPath: "/usr/bin/ssh")
        ssh.arguments = ["-o", "BatchMode=yes", "-o", "ConnectTimeout=8"] + (key.isEmpty ? [] : ["-i", key]) + [host, "true"]
        let errors = Pipe()
        ssh.standardError = errors
        ssh.standardOutput = FileHandle.nullDevice
        do { try ssh.run() } catch { return error.localizedDescription }
        let text = String(decoding: errors.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        ssh.waitUntilExit()
        if ssh.terminationStatus == 0 { return nil }
        return text.split(separator: "\n").last.map(String.init) ?? "ssh failed."
    }

    private func startHelper(host: String, key: String) {
        port = Self.freePort()
        let process = Process()
        process.executableURL = Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/sarissio")
        process.arguments = ["app", "--ssh", host, "--port", String(port)] + (key.isEmpty ? [] : ["--ssh-key", key])
        process.standardOutput = FileHandle.nullDevice
        do { try process.run() } catch { return fail("Sarissio could not start", error.localizedDescription) }
        helper = process
        load(tries: 50)
    }

    private func load(tries: Int) {
        guard let process = helper else { return }
        if !process.isRunning { return fail("Sarissio stopped", "The background program ended. Try again, or change the server.") }
        let url = URL(string: "http://127.0.0.1:\(port)/")!
        URLSession.shared.dataTask(with: url) { _, response, _ in
            DispatchQueue.main.async {
                guard self.helper === process else { return }
                if response != nil { self.web.load(URLRequest(url: url)) }
                else if tries > 0 { DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { self.load(tries: tries - 1) } }
                else { self.fail("Sarissio did not answer", "The background program started but its page did not load.") }
            }
        }.resume()
    }

    private func stopHelper() {
        guard let process = helper else { return }
        helper = nil
        process.terminate()
        process.waitUntilExit()
    }

    private static func freePort() -> UInt16 {
        let socketHandle = socket(AF_INET, SOCK_STREAM, 0)
        defer { close(socketHandle) }
        var address = sockaddr_in()
        address.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        address.sin_family = sa_family_t(AF_INET)
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        var length = socklen_t(MemoryLayout<sockaddr_in>.size)
        withUnsafeMutablePointer(to: &address) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                _ = Darwin.bind(socketHandle, $0, length)
                _ = getsockname(socketHandle, $0, &length)
            }
        }
        return UInt16(bigEndian: address.sin_port)
    }

    private func show(_ text: String) {
        web.loadHTMLString("<body style=\"font:15px -apple-system;color:#888;display:grid;place-items:center;height:90vh\">\(escaped(text))</body>", baseURL: nil)
    }

    private func escaped(_ text: String) -> String {
        text.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
    }

    private func fail(_ title: String, _ detail: String) {
        show(title)
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.addButton(withTitle: "Try Again")
        alert.addButton(withTitle: "Change Server")
        alert.addButton(withTitle: "Quit")
        switch alert.runModal() {
        case .alertFirstButtonReturn: connect()
        case .alertSecondButtonReturn: changeServer(nil)
        default: NSApp.terminate(nil)
        }
    }

    // MARK: the page

    /// Links to other sites open in the browser; the window keeps to the app's own page.
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                 for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        if let url = action.request.url, ["http", "https"].contains(url.scheme ?? "") { NSWorkspace.shared.open(url) }
        return nil
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        if action.shouldPerformDownload { return decisionHandler(.download) }
        if let url = action.request.url, ["http", "https"].contains(url.scheme ?? ""), url.host != "127.0.0.1" {
            NSWorkspace.shared.open(url)
            return decisionHandler(.cancel)
        }
        decisionHandler(.allow)
    }

    func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
        download.delegate = self
    }

    func download(_ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String,
                  completionHandler: @escaping (URL?) -> Void) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = suggestedFilename
        completionHandler(panel.runModal() == .OK ? panel.url : nil)
    }

    // MARK: the menu

    /// The code the first-run page asks for; it is only there until the account is made.
    @objc func copySetupCode(_ sender: Any?) {
        let file = dataFolder.appendingPathComponent("setup-code")
        guard let code = try? String(contentsOf: file, encoding: .utf8) else {
            let alert = NSAlert()
            alert.messageText = "There is no setup code"
            alert.informativeText = "An account already exists on this Mac."
            alert.runModal()
            return
        }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(code.trimmingCharacters(in: .whitespacesAndNewlines), forType: .string)
    }

    @objc func reload(_ sender: Any?) { web.reload() }

    private func buildMenu() {
        let main = NSMenu()
        func add(_ title: String, _ items: [(String, Selector?, String)]) {
            let menu = NSMenu(title: title)
            for (name, action, key) in items {
                if name == "-" { menu.addItem(.separator()) } else { menu.addItem(withTitle: name, action: action, keyEquivalent: key) }
            }
            let item = NSMenuItem()
            item.submenu = menu
            main.addItem(item)
        }
        add("Sarissio", [("About Sarissio", #selector(NSApplication.orderFrontStandardAboutPanel(_:)), ""), ("-", nil, ""),
                         ("Change Server…", #selector(changeServer(_:)), ","), ("Copy Setup Code", #selector(copySetupCode(_:)), ""), ("-", nil, ""),
                         ("Quit Sarissio", #selector(NSApplication.terminate(_:)), "q")])
        add("Edit", [("Undo", Selector(("undo:")), "z"), ("Redo", Selector(("redo:")), "Z"), ("-", nil, ""),
                     ("Cut", #selector(NSText.cut(_:)), "x"), ("Copy", #selector(NSText.copy(_:)), "c"),
                     ("Paste", #selector(NSText.paste(_:)), "v"), ("Select All", #selector(NSText.selectAll(_:)), "a")])
        add("View", [("Reload", #selector(reload(_:)), "r")])
        add("Window", [("Minimize", #selector(NSWindow.performMiniaturize(_:)), "m"), ("Close", #selector(NSWindow.performClose(_:)), "w")])
        NSApp.mainMenu = main
    }
}

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()

import AppKit
import ServiceManagement
import SwiftUI

/// Runs the sync program that is inside the app and keeps what it says.
/// The program does the sending; this is only its face.
@MainActor
final class Sync: ObservableObject {
    enum State: Equatable { case setup, connecting, connected, lost, paused }

    @Published var state: State = .setup
    @Published var server = UserDefaults.standard.string(forKey: "server") ?? ""
    @Published var message = ""
    @Published var interval: Int?
    @Published var projects: Int?
    @Published var today = 0
    @Published var lastSent: Date?
    @Published var progress: (sent: Int, total: Int)?
    /// A round somebody asked for is under way, and then what came of it, for a moment.
    @Published var syncing = false
    @Published var result: String?

    private var process: Process?
    private var input: Pipe?
    private var pending = Data()

    private var keyFile: URL {
        let home = ProcessInfo.processInfo.environment["HOME"] ?? NSHomeDirectory()
        return URL(fileURLWithPath: home).appendingPathComponent(".local/share/sarissio/sync-key")
    }

    var hasKey: Bool { FileManager.default.fileExists(atPath: keyFile.path) }

    init() {
        if UserDefaults.standard.string(forKey: "day") == Self.day() { today = UserDefaults.standard.integer(forKey: "today") }
        if !server.isEmpty && hasKey { start() }
    }

    static func day() -> String { Date().formatted(.iso8601.year().month().day()) }

    private var program: URL { Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/sarissio") }

    /// With a key, the program saves it where it keeps it; without one it reads the saved one.
    func start(key: String? = nil) {
        stop()
        message = ""
        state = .connecting
        syncing = true
        let run = Process(), out = Pipe(), errors = Pipe(), input = Pipe()
        run.executableURL = program
        run.arguments = ["sync", "--server", server, "--json"] + (key == nil ? [] : ["--new-key"])
        var environment = ProcessInfo.processInfo.environment
        environment.removeValue(forKey: "SARISSIO_KEY")
        run.environment = environment
        run.standardOutput = out
        run.standardError = errors
        run.standardInput = input
        out.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            if data.isEmpty { handle.readabilityHandler = nil; return }
            Task { @MainActor in self?.read(data, from: run) }
        }
        run.terminationHandler = { [weak self] ended in
            let said = String(decoding: errors.fileHandleForReading.availableData, as: UTF8.self)
            Task { @MainActor in self?.ended(ended, saying: said) }
        }
        do {
            try run.run()
        } catch {
            state = .setup
            message = "The sync program could not start: \(error.localizedDescription)"
            return
        }
        // Left open afterwards: the program ends when it closes, so it never outlives the app.
        if let key { input.fileHandleForWriting.write(Data((key + "\n").utf8)) }
        process = run
        self.input = input
    }

    func stop() {
        input?.fileHandleForWriting.closeFile()
        process?.terminate()
        process = nil
        input = nil
        pending = Data()
        progress = nil
        syncing = false
        result = nil
    }

    private func ended(_ ended: Process, saying said: String) {
        guard ended === process else { return }
        process = nil
        syncing = false
        state = .setup
        // The prompt for the key is not news.
        message = said.components(separatedBy: "\n").last { !$0.isEmpty && !$0.hasPrefix("Paste the sync key") } ?? "The sync program stopped."
    }

    private func read(_ data: Data, from run: Process) {
        guard run === process else { return }
        pending.append(data)
        while let end = pending.firstIndex(of: 10) {
            let line = pending.subdata(in: pending.startIndex..<end)
            pending.removeSubrange(pending.startIndex...end)
            if let event = try? JSONSerialization.jsonObject(with: line) as? [String: Any] { take(event) }
        }
    }

    func take(_ event: [String: Any]) {
        let number = { (key: String) in (event[key] as? NSNumber)?.intValue ?? 0 }
        switch event["event"] as? String {
        case "connected":
            state = .connected
            interval = number("interval")
            message = ""
        case "back":
            state = .connected
            message = ""
        case "progress":
            progress = (number("sent"), number("total"))
        case "sent":
            state = .connected
            progress = nil
            projects = number("projects")
            count(number("sent"))
            if syncing { finished(number("sent")) }
        case "failed":
            syncing = false
            message = event["message"] as? String ?? "Something went wrong."
            // A key the server refuses will not get better by waiting.
            if message.contains("sync key is not right") {
                stop()
                state = .setup
            } else {
                state = .lost
            }
        default:
            break
        }
    }

    private func finished(_ sent: Int) {
        syncing = false
        let said = sent == 0 ? "Up to date" : "Sent \(sent) chat\(sent == 1 ? "" : "s")"
        result = said
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: .seconds(4))
            if self?.result == said { self?.result = nil }
        }
    }

    private func count(_ sent: Int) {
        if UserDefaults.standard.string(forKey: "day") != Self.day() { today = 0 }
        guard sent > 0 else { return }
        today += sent
        lastSent = Date()
        UserDefaults.standard.set(Self.day(), forKey: "day")
        UserDefaults.standard.set(today, forKey: "today")
    }

    func connect(address: String, key: String, atLogin: Bool) {
        let typed = address.trimmingCharacters(in: .whitespaces)
        server = typed.contains("://") ? typed : "http://" + typed
        while server.hasSuffix("/") { server.removeLast() }
        let key = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard server.count > 7 else { return message = "Enter the server's address." }
        guard !key.isEmpty, key.allSatisfy(\.isHexDigit) else { return message = "That is not a sync key." }
        UserDefaults.standard.set(server, forKey: "server")
        removeOldBackgroundSync()
        startAtLogin(atLogin)
        start(key: key)
    }

    /// `sync --install` left one running: two would send the same chats.
    private func removeOldBackgroundSync() {
        let run = Process()
        run.executableURL = program
        run.arguments = ["sync", "--uninstall"]
        run.standardOutput = FileHandle.nullDevice
        run.standardError = FileHandle.nullDevice
        try? run.run()
        run.waitUntilExit()
    }

    var atLogin: Bool { SMAppService.mainApp.status == .enabled }

    func startAtLogin(_ on: Bool) {
        do {
            if on { try SMAppService.mainApp.register() } else if atLogin { try SMAppService.mainApp.unregister() }
        } catch {
            message = "Could not change start at login: \(error.localizedDescription)"
        }
        objectWillChange.send()
    }

    func pause() {
        stop()
        state = .paused
    }

    func openStudio() {
        if let url = URL(string: server) { NSWorkspace.shared.open(url) }
    }

    func changeServer() {
        stop()
        message = ""
        state = .setup
    }
}

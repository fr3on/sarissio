import SwiftUI

struct Panel: View {
    @ObservedObject var sync: Sync

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            header
            if sync.state == .setup {
                Setup(sync: sync)
            } else {
                Running(sync: sync)
            }
        }
        .padding(14)
        .frame(width: 320)
    }

    private var header: some View {
        HStack(spacing: 10) {
            Image(nsImage: iconImage(40)).resizable().frame(width: 40, height: 40)
            VStack(alignment: .leading, spacing: 2) {
                Text(sync.state == .setup ? "Connect to your server" : "Sarissio Sync").font(.system(size: 13, weight: .semibold))
                if sync.state != .setup {
                    HStack(spacing: 5) {
                        Circle().fill(colour).frame(width: 7, height: 7)
                        Text(line).font(.system(size: 11.5)).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
            }
            Spacer()
            if sync.state != .setup {
                Menu {
                    Toggle("Start when I log in", isOn: Binding(get: { sync.atLogin }, set: { sync.startAtLogin($0) }))
                    Button("Change server or key…") { sync.changeServer() }
                } label: { Image(systemName: "gearshape") }
                    .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                    .accessibilityLabel("Settings")
            }
        }
    }

    private var host: String { URL(string: sync.server)?.host() ?? sync.server }

    private var line: String {
        switch sync.state {
        case .connected: "Connected · \(host)"
        case .connecting: "Connecting to \(host)…"
        case .lost: "Not working"
        case .paused: "Paused"
        case .setup: ""
        }
    }

    private var colour: Color {
        switch sync.state {
        case .connected: .green
        case .lost: .orange
        default: .gray
        }
    }
}

private struct Card: View {
    let title: String, value: String, note: String

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.system(size: 11)).foregroundStyle(.secondary)
            Text(value).font(.system(size: 22, weight: .semibold, design: .monospaced))
            Text(note).font(.system(size: 11)).foregroundStyle(.secondary).lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(10)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
    }
}

private struct Running: View {
    @ObservedObject var sync: Sync

    var body: some View {
        if sync.state == .lost {
            Text(sync.message).font(.system(size: 12)).fixedSize(horizontal: false, vertical: true)
            Text("Your chats stay on this Mac and are sent when it works again.").font(.system(size: 11.5)).foregroundStyle(.secondary)
        } else {
            HStack(spacing: 8) {
                Card(title: "Sent today", value: "\(sync.today)", note: sync.lastSent.map { "last at \($0.formatted(date: .omitted, time: .shortened))" } ?? "nothing new yet")
                Card(title: "Projects on", value: sync.projects.map(String.init) ?? "–", note: sync.projects == 0 ? "choose them in the studio" : "chosen in the studio")
            }
            if let progress = sync.progress {
                ProgressView(value: Double(progress.sent), total: Double(max(progress.total, 1))) {
                    Text("Sending \(progress.total) chats").font(.system(size: 11.5))
                }
            }
            if let interval = sync.interval {
                Text(interval == 0 ? "Sends when you press Sync now." : "Sends every \(interval >= 3600 ? "\(interval / 3600) h" : "\(interval / 60) min"). Change it in the studio.")
                    .font(.system(size: 11.5)).foregroundStyle(.secondary)
            }
        }
        // Starting again makes the program send at once.
        Button { sync.start() } label: {
            HStack(spacing: 6) {
                if sync.syncing { ProgressView().controlSize(.small) }
                Text(sync.syncing ? "Syncing…" : sync.result ?? (sync.state == .paused ? "Resume" : sync.state == .lost ? "Try now" : "Sync now"))
            }.frame(maxWidth: .infinity)
        }
        .buttonStyle(.borderedProminent).controlSize(.large).tint(.primary)
        .disabled(sync.syncing || sync.state == .connecting || sync.progress != nil)
        Divider()
        HStack {
            Button("Open studio") { sync.openStudio() }
            Spacer()
            if sync.state != .paused { Button("Pause") { sync.pause() } }
            Button("Quit") { NSApp.terminate(nil) }
        }
        .buttonStyle(.plain).font(.system(size: 12))
    }
}

private struct Setup: View {
    @ObservedObject var sync: Sync
    @State private var address = ""
    @State private var key = ""
    @State private var atLogin = true

    var body: some View {
        Text("Make a sync key in the studio, under Settings, Sync & Import.").font(.system(size: 11.5)).foregroundStyle(.secondary)
        VStack(alignment: .leading, spacing: 4) {
            Text("Server").font(.system(size: 12))
            TextField("http://192.168.1.10:25600", text: $address).textFieldStyle(.roundedBorder)
            Text("Sync key").font(.system(size: 12)).padding(.top, 4)
            SecureField("Paste it here", text: $key).textFieldStyle(.roundedBorder).onSubmit(connect)
        }
        .onAppear { address = sync.server }
        Toggle("Start when I log in", isOn: $atLogin).toggleStyle(.switch).controlSize(.small).font(.system(size: 12))
        if !sync.message.isEmpty {
            Text(sync.message).font(.system(size: 11.5)).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
        }
        Button(action: connect) { Text("Connect").frame(maxWidth: .infinity) }
            .buttonStyle(.borderedProminent).controlSize(.large).tint(.primary)
        Text("Chats travel over your network without encryption, with keys removed by pattern (it can miss some). Only projects you switch on in the studio are sent.")
            .font(.system(size: 10.5)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        HStack {
            Spacer()
            Button("Quit") { NSApp.terminate(nil) }.buttonStyle(.plain).font(.system(size: 12))
        }
    }

    private func connect() {
        sync.connect(address: address, key: key, atLogin: atLogin)
        if sync.state == .connecting { key = "" }
    }
}

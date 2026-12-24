import AppKit
import SwiftUI

@main
struct SarissioSync: App {
    @StateObject private var sync = Sync()

    var body: some Scene {
        MenuBarExtra {
            Panel(sync: sync)
        } label: {
            Image(nsImage: markImage(17))
            // Something next to the mark when it needs a look.
            if sync.state == .lost { Text("!") }
        }
        .menuBarExtraStyle(.window)
    }
}

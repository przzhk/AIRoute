import SwiftUI
import UserNotifications

@main
enum Entry {
    static func main() {
        let args = CommandLine.arguments
        if let i = args.firstIndex(of: "--self-check") {
            exit(SelfCheck.run(path: i + 1 < args.count ? args[i + 1] : "docs/mac/sample-events.jsonl"))
        }
        // one instance: hand over to the running app
        if let id = Bundle.main.bundleIdentifier,
           let other = NSRunningApplication.runningApplications(withBundleIdentifier: id).first(where: { $0.processIdentifier != getpid() }) {
            if !Flags.hidden { other.activate() }
            exit(0)
        }
        AIRouteApp.main()
    }
}

/// Launch flags for UI work: `--demo` runs the backend with fake state; `--screen`, `--appearance`, `--show` pick what to open.
enum Flags {
    static let demo = CommandLine.arguments.contains("--demo") || ProcessInfo.processInfo.environment["AIROUTE_DEMO"] == "1"
    /// Autostart and run-once open the app with `--hidden`: menu bar only, no window.
    static let hidden = CommandLine.arguments.contains("--hidden")
    /// Only the `--name=value` form: AppKit takes a bare argument for a file to open and then skips the main window.
    static func value(_ name: String) -> String? {
        CommandLine.arguments.first { $0.hasPrefix(name + "=") }.map { String($0.dropFirst(name.count + 1)) }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let store = Store(demo: Flags.demo)
    private var quitting = false
    private var poweringOff = false

    func applicationDidFinishLaunching(_ note: Notification) {
        NSApp.setActivationPolicy(Flags.hidden ? .accessory : .regular)
        if Flags.demo { print("pid \(getpid())"); fflush(stdout) }
        if let a = Flags.value("--appearance") { NSApp.appearance = NSAppearance(named: a == "dark" ? .darkAqua : .aqua) }
        // logout, restart, shutdown: thaw the AI apps before macOS asks them to quit (ipc.md section 4)
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.willPowerOffNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.poweringOff = true
                self?.store.send("session_ending")
                // a sheet would keep AppKit from terminating and stall the logout
                self?.store.sheet = nil
                // a cancelled logout sends nothing, so stop treating a later quit as one
                Timer.scheduledTimer(withTimeInterval: 120, repeats: false) { _ in MainActor.assumeIsolated { self?.poweringOff = false } }
            }
        }
        store.boot()
        if !Flags.hidden { NSApp.activate() }
        if Flags.demo { demoFlags() }
    }

    private func demoFlags() {
        if let s = Flags.value("--screen"), let screen = Screen(rawValue: s) { store.screen = screen }
        Task {
            try? await Task.sleep(nanoseconds: 1_200_000_000)
            switch Flags.value("--show") {
            case "setup": store.setupShown = true
            case "server": store.server.reset(); store.sheet = .server; await DemoServer.run(store)
            case "menu": showMenuPreview()
            case "mini": break
            case let other?: store.sheet = SheetKind(rawValue: other)
            case nil: break
            }
            if let phase = Flags.value("--link"), phase == "lost" { store.send("retry_link") }
            if Flags.value("--power") == "off" { store.set("togglePower", NSNull()) }
            guard let path = Flags.value("--shot") else { return }
            try? await Task.sleep(nanoseconds: UInt64((Double(Flags.value("--wait") ?? "") ?? 1.5) * 1e9))
            let title = ["mini": "Мини-окно", "menu": "Меню"][Flags.value("--show") ?? ""] ?? "AIRoute"
            await DemoShot.take(to: path, windowTitle: title)
            store.quit()
        }
    }

    private var menuPreview: NSWindow?

    /// The menu bar popover cannot be opened from code, so demo shots show its content in a window.
    private func showMenuPreview() {
        let view = MenuBarPanel(store: store).foregroundStyle(Palette.text)
            .background(TideBackground(tone: .idle))
        let w = NSWindow(contentViewController: NSHostingController(rootView: view))
        w.title = "Меню"
        w.styleMask = [.titled, .fullSizeContentView]
        w.titlebarAppearsTransparent = true
        w.titleVisibility = .hidden
        w.makeKeyAndOrderFront(nil)
        menuPreview = w
    }

    func applicationShouldHandleReopen(_ app: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if !hasVisibleWindows { store.openMain() }
        return true
    }

    func applicationDidBecomeActive(_ note: Notification) { store.becameActive() }
    func applicationShouldTerminateAfterLastWindowClosed(_ app: NSApplication) -> Bool { false }

    func applicationShouldTerminate(_ app: NSApplication) -> NSApplication.TerminateReply {
        if quitting { return .terminateLater }
        quitting = true
        Task {
            let left = await store.backend.stop()
            // no dialog during logout: it would hold the logout up
            if !left.isEmpty && !self.poweringOff {
                let alert = NSAlert()
                alert.messageText = "Не всё удалось вернуть как было. ИИ-сервисы пока остаются закрыты"
                alert.informativeText = left.joined(separator: "\n")
                alert.runModal()
            }
            app.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}

struct AIRouteApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private var store: Store { delegate.store }

    var body: some Scene {
        Window("AIRoute", id: "main") {
            RootView(store: store)
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1020, height: 740)
        .defaultLaunchBehavior(Flags.hidden ? .suppressed : .presented)
        .restorationBehavior(.disabled)
        .commands {
            CommandGroup(replacing: .appTermination) {
                Button("Завершить AIRoute") { store.quit() }.keyboardShortcut("q")
            }
            CommandGroup(replacing: .appSettings) {
                Button("Настройки…") { store.screen = .settings; store.openMain() }.keyboardShortcut(",")
            }
            CommandGroup(after: .sidebar) {
                ForEach(Array(Screen.allCases.enumerated()), id: \.element) { i, s in
                    Button(s.title) { store.screen = s; store.openMain() }.keyboardShortcut(KeyEquivalent(Character("\(i + 1)")))
                }
            }
        }

        Window("Мини-окно", id: "mini") {
            MiniView(store: store)
                .foregroundStyle(Palette.text)
        }
        .windowStyle(.hiddenTitleBar)
        .windowResizability(.contentSize)
        .windowLevel(.floating)
        .defaultLaunchBehavior(Flags.value("--show") == "mini" ? .presented : .suppressed)
        .restorationBehavior(.disabled)

        MenuBarExtra {
            MenuBarPanel(store: store)
        } label: {
            MenuBarIcon(store: store)
        }
        .menuBarExtraStyle(.window)
    }
}

struct MenuBarIcon: View {
    var store: Store
    @Environment(\.openWindow) private var openWindow
    var body: some View {
        let s = store.state
        let symbol: String = switch s.map(Words.tone) {
        case .good?, .busy?: "drop.fill"
        case .warn?, .danger?: "exclamationmark.triangle.fill"
        case .frost?: "snowflake"
        default: "drop"
        }
        Image(systemName: symbol).accessibilityLabel("AIRoute: \(s.map(Words.stateWord) ?? "запуск")")
            // the only view alive after a `--hidden` start
            .onAppear { store.openMain = { openMainWindow(openWindow) } }
    }
}

/// Shows the main window, giving a `--hidden` app its Dock icon first.
@MainActor
func openMainWindow(_ openWindow: OpenWindowAction) {
    NSApp.setActivationPolicy(.regular)
    openWindow(id: "main")
    NSApp.activate()
}

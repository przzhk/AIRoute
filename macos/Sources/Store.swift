import SwiftUI
import Observation
import ServiceManagement
import UserNotifications
import UniformTypeIdentifiers

enum Screen: String, CaseIterable, Identifiable {
    case home, proxies, apps, settings
    var id: String { rawValue }
    var title: String { ["home": "Главная", "proxies": "Прокси", "apps": "Программы", "settings": "Настройки"][rawValue]! }
    var symbol: String { ["home": "water.waves", "proxies": "point.3.connected.trianglepath.dotted", "apps": "square.grid.2x2", "settings": "gearshape"][rawValue]! }
}

enum SheetKind: String, Identifiable {
    case addProxy, server, reputation, ownDomains, traffic, envVars, eventLog
    var id: String { rawValue }
}

struct Toast: Identifiable, Equatable { let id = UUID(); var text: String; var bad: Bool }

enum InstallJob: Equatable { case running(InstallProgress), failed(String) }
enum Ping: Equatable { case waiting, ok(Int64), failed }

@MainActor @Observable
final class Store {
    var state: CoreState?
    var screen: Screen = .home
    var sheet: SheetKind?
    var setupShown = false
    var fatal: String?
    /// The backend is gone and AI sites may still be blocked: offer `release`.
    var canRelease = false
    var toasts: [Toast] = []
    var events: [LinkEvent] = []
    var latency: [LatencyPoint] = []
    var stats: Stats?
    var checks: [CheckItem]?
    var checking = false
    var speed: [String: Double] = [:]
    var measuring = false
    var pings: [String: Ping] = [:]
    var reputation: Reputation?
    var reputationBusy = false
    var installed: [String: Bool] = [:]
    var offers: [String: AppOffer] = [:]
    var installs: [String: InstallJob] = [:]
    var icons: [String: NSImage] = [:]
    var server = ServerFlow()

    @ObservationIgnored var backend: Backend!
    @ObservationIgnored var openMain: () -> Void = {}
    @ObservationIgnored private var crashes: [Date] = []
    @ObservationIgnored private var sawState = false
    let demo: Bool

    init(demo: Bool) { self.demo = demo }

    // MARK: lifecycle

    static func backendURL() -> URL {
        Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent("airoute-backend")
    }

    func boot() {
        backend = Backend(url: Self.backendURL(), demo: demo)
        backend.onEvent = { [weak self] name, data in MainActor.assumeIsolated { self?.event(name, data) } }
        backend.onExit = { [weak self] code, crashed in MainActor.assumeIsolated { self?.exited(code, crashed) } }
        launch()
    }

    private func launch() {
        do { try backend.start() } catch {
            fatal = "Не получилось запустить фоновую службу: \(error.localizedDescription)"
            return
        }
        Task {
            guard let r: HelloResult = await request("hello", ["protocol": 1]) else { return }
            take(r.state)
            events = await request("get_events") ?? []
            latency = await request("get_latency") ?? []
            installed = await request("get_installed_apps") ?? [:]
            let found: [AppOffer] = await request("app_offers") ?? []
            offers = Dictionary(found.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
            reputation = await request("get_reputation", quiet: true)
            stats = await request("get_stats", quiet: true)
            let urls: [String: String] = await request("get_app_icons", ["refresh": false], quiet: true) ?? [:]
            icons = urls.compactMapValues { url in
                guard let comma = url.firstIndex(of: ","), let d = Data(base64Encoded: String(url[url.index(after: comma)...])),
                      let img = NSImage(data: d), (img.representations.first?.pixelsWide ?? 0) > 8 else { return nil }
                return img
            }
        }
    }

    private func exited(_ code: Int32, _ crashed: Bool) {
        sawState = false
        if !crashed && [0, 1, 3].contains(code) {
            fatal = fatal ?? "Фоновая служба AIRoute остановилась (код \(code))"
            canRelease = code != 3
            return
        }
        crashes = crashes.filter { $0.timeIntervalSinceNow > -60 } + [Date()]
        if crashes.count >= 5 {
            // never `release` on our own: the block must hold until the user decides otherwise
            fatal = "Фоновая служба AIRoute падает раз за разом. ИИ-сервисы остаются закрыты, чтобы не выйти в сеть с вашего адреса."
            canRelease = true
            return
        }
        let delay = Double(1 << (crashes.count - 1))
        Task { try? await Task.sleep(nanoseconds: UInt64(delay * 1e9)); launch() }
    }

    func retryBackend() {
        fatal = nil; canRelease = false; crashes = []
        launch()
    }

    func releaseSettings() {
        guard confirm("Вернуть настройки macOS как были? ИИ-сервисы начнут подключаться напрямую, с вашего настоящего адреса.", "Вернуть настройки") else { return }
        Task {
            if await backend.release() {
                canRelease = false
                fatal = "Настройки macOS возвращены. ИИ-сервисы теперь подключаются напрямую."
            } else {
                toast("Не всё удалось вернуть: ИИ-сервисы остаются закрыты", bad: true)
            }
        }
    }

    private func take(_ s: CoreState) {
        if let old = state, s.revision < old.revision, backend.running, sawState { return }
        sawState = true
        let first = state == nil
        withAnimation(Motion.spring) { state = s }
        applyTheme(s.theme)
        if first && !s.setupDone && s.proxies.isEmpty { setupShown = true }
    }

    private func event(_ name: String, _ data: Data) {
        func dec<T: Decodable>(_ t: T.Type) -> T? { try? JSONDecoder().decode(t, from: data) }
        switch name {
        case "state": if let s = dec(CoreState.self) { take(s) }
        case "stats": stats = dec(Stats.self)
        case "latency":
            guard let p = dec(LatencyPoint.self) else { return }
            if let last = latency.last, last.ts / 5000 == p.ts / 5000 { latency[latency.count - 1] = p } else { latency.append(p) }
            if latency.count > 120 { latency.removeFirst(latency.count - 120) }
        case "link_event": if let e = dec(LinkEvent.self) { events.insert(e, at: 0); events = Array(events.prefix(50)) }
        case "install": if let p = dec(InstallProgress.self) { installs[p.target] = .running(p) }
        case "server": server.progress = dec(ServerProgress.self)
        case "notify": if let n = dec(Notice.self), !demo { notify(n) }
        case "fatal": fatal = dec(Fatal.self)?.message
        default: break
        }
    }

    // MARK: requests

    /// Sends a request; errors become toasts unless `quiet`.
    @discardableResult
    func request<T: Decodable>(_ method: String, _ params: [String: Any]? = nil, quiet: Bool = false) async -> T? {
        do {
            let data = try await backend.call(method, params)
            return try JSONDecoder().decode(T.self, from: data)
        } catch {
            if !quiet { toast(error.localizedDescription, bad: true) }
            return nil
        }
    }

    func send(_ method: String, _ params: [String: Any]? = nil) {
        Task {
            do { _ = try await backend.call(method, params) } catch { toast(error.localizedDescription, bad: true) }
        }
    }

    func apply(_ a: Applied, _ done: String? = nil) {
        take(a.state)
        (a.msgs + (a.msgs.isEmpty ? done.map { [$0] } ?? [] : [])).forEach { toast($0) }
        a.errors.forEach { toast($0, bad: true) }
    }

    @discardableResult
    func change(_ method: String, _ params: [String: Any]? = nil, done: String? = nil) async -> Bool {
        guard let a: Applied = await request(method, params) else { return false }
        apply(a, done)
        return true
    }

    func set(_ name: String, _ value: Any) {
        Task { await change("set_option", ["name": name, "value": value]) }
    }

    func option(_ name: String, _ current: @escaping (CoreState) -> Bool) -> Binding<Bool> {
        Binding(get: { self.state.map(current) ?? false }, set: { self.set(name, $0) })
    }

    func toast(_ text: String, bad: Bool = false) {
        let t = Toast(text: text, bad: bad)
        withAnimation(Motion.spring) { toasts.append(t); if toasts.count > 3 { toasts.removeFirst() } }
        Task {
            try? await Task.sleep(nanoseconds: bad ? 8_000_000_000 : 3_500_000_000)
            withAnimation(Motion.spring) { toasts.removeAll { $0.id == t.id } }
        }
    }

    // MARK: actions

    var power: Binding<Bool> { Binding(get: { self.state?.on ?? false }, set: { _ in self.togglePower() }) }

    func togglePower() {
        guard let s = state else { return }
        if s.proxies.isEmpty { sheet = .addProxy; openMain(); return }
        let open = s.apps.filter(\.running).map(\.name)
        if s.on && !open.isEmpty {
            let alert = NSAlert()
            alert.messageText = "Выключить AIRoute?"
            alert.informativeText = "\(Words.list(open)) \(open.count > 1 ? "открыты и сразу выйдут" : "открыт и сразу выйдет") в сеть с вашим настоящим адресом. Если закрыть \(open.count > 1 ? "их" : "его"), несохранённый текст и идущие задачи могут потеряться."
            // Return does nothing here: both choices have a cost (lost work or the real IP), so it takes a click.
            alert.addButton(withTitle: "Выключить").keyEquivalent = ""
            alert.addButton(withTitle: "Отмена").keyEquivalent = "\u{1b}"
            alert.addButton(withTitle: open.count > 1 ? "Закрыть их и выключить" : "Закрыть его и выключить").hasDestructiveAction = true
            switch alert.runModal() {
            case .alertFirstButtonReturn: set("togglePower", NSNull())
            case .alertThirdButtonReturn:
                let ids = s.apps.filter(\.running).map(\.id)
                Task { if (try? await backend.call("close_apps", ["ids": ids])) != nil { set("togglePower", NSNull()) } }
            default: break
            }
            return
        }
        set("togglePower", NSNull())
    }

    func runChecks() {
        guard !checking else { return }
        checking = true
        Task { let r: [CheckItem]? = await request("run_checks"); withAnimation(Motion.spring) { checks = r; checking = false } }
    }

    func runSpeed() {
        guard !measuring, let id = state?.active else { return }
        measuring = true
        Task { if let v: Double = await request("run_speed") { speed[id] = v }; measuring = false }
    }

    func ping(_ id: String) {
        pings[id] = .waiting
        Task { let ms: Int64? = await request("ping_proxy", ["id": id], quiet: true); pings[id] = ms.map(Ping.ok) ?? .failed }
    }

    func checkReputation() {
        reputationBusy = true
        Task { if let r: Reputation = await request("check_reputation") { reputation = r }; reputationBusy = false }
    }

    func install(_ target: String) {
        installs[target] = .running(InstallProgress(target: target, stage: "prepare", percent: nil))
        Task {
            do {
                _ = try await backend.call("install_tool", ["tool": target])
                installs[target] = nil
                installed = await request("get_installed_apps") ?? installed
                toast("Установлено и подключено")
            } catch {
                if error.localizedDescription.lowercased().contains("отменен") { installs[target] = nil }
                else { installs[target] = .failed(error.localizedDescription) }
            }
        }
    }

    func appAction(_ method: String, _ id: String) {
        Task { if let msg: String = await request(method, ["id": id]) { toast(msg) } }
    }

    func restart(_ app: AppView) {
        let alert = NSAlert()
        alert.messageText = "Перезапустить \(app.name)?"
        alert.informativeText = "Несохранённый текст и запущенные в программе задачи могут потеряться."
        destructive(alert, "Перезапустить")
        if alert.runModal() == .alertFirstButtonReturn { appAction("restart_app", app.id) }
    }

    func confirm(_ question: String, _ button: String) -> Bool {
        let alert = NSAlert()
        alert.messageText = question
        destructive(alert, button)
        return alert.runModal() == .alertFirstButtonReturn
    }

    /// No default button: Return does nothing, Escape cancels, the action takes a deliberate click.
    private func destructive(_ alert: NSAlert, _ button: String) {
        let action = alert.addButton(withTitle: button)
        action.hasDestructiveAction = true
        action.keyEquivalent = ""
        alert.addButton(withTitle: "Отмена").keyEquivalent = "\u{1b}"
    }

    /// AppKit will not terminate under a sheet, so close it first. A timer, not a main-queue task:
    /// `.terminateLater` needs the main queue free to finish the shutdown.
    func quit() {
        sheet = nil
        Timer.scheduledTimer(withTimeInterval: 0.4, repeats: false) { _ in MainActor.assumeIsolated { NSApp.terminate(nil) } }
    }

    func becameActive() { if state != nil { send("check_programs") } }

    // MARK: mac integration

    func applyTheme(_ theme: String) {
        guard Flags.value("--appearance") == nil else { return }
        NSApp.appearance = theme == "light" ? NSAppearance(named: .aqua) : theme == "dark" ? NSAppearance(named: .darkAqua) : nil
    }

    func setAutostart(_ on: Bool) {
        // demo mode never touches system settings
        if !demo {
            do { if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() } }
            catch { toast("Не получилось изменить автозапуск: \(error.localizedDescription)", bad: true); return }
        }
        set("autostart", on)
    }

    private func notify(_ n: Notice) {
        let center = UNUserNotificationCenter.current()
        center.requestAuthorization(options: [.alert, .sound]) { ok, _ in
            guard ok else { return }
            let c = UNMutableNotificationContent()
            c.title = n.title; c.body = n.body
            center.add(UNNotificationRequest(identifier: UUID().uuidString, content: c, trigger: nil))
        }
    }

    func exportSettings(withPasswords: Bool) {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.json]
        panel.nameFieldStringValue = "airoute-settings.json"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        Task { if let msg: String = await request("export_settings", ["path": url.path, "withPasswords": withPasswords]) { toast(msg) } }
    }

    func importSettings() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        Task { await change("import_settings", ["path": url.path]) }
    }
}

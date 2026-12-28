import SwiftUI
import Observation

/// Own-server flow state (app/src/store/server.rs).
@MainActor @Observable
final class ServerFlow {
    enum Work: Equatable { case connect, install, check, remove }
    enum Step: Equatable { case login, busy(Work), plan(ServerReply.Plan), newPassword, keyLocked, keyChanged(String), portClosed(Int), slowed, done(String) }

    var step: Step = .login
    var host = ""
    var port = "22"
    var user = "root"
    var password = ""
    var keyPath = ""
    var passphrase = ""
    var fresh = ""
    var error: String?
    var progress: ServerProgress?
    var cancelling = false
    /// Set when the flow removes an installed server.
    var removing: ServerView?
    @ObservationIgnored private var trusted: String?

    func reset(removing: ServerView? = nil) {
        step = .login; error = nil; progress = nil; cancelling = false; trusted = nil
        password = ""; passphrase = ""; fresh = ""; keyPath = ""
        self.removing = removing
        host = removing?.host ?? ""; port = String(removing?.port ?? 22); user = removing?.user ?? "root"
    }

    private var login: [String: Any] {
        let auth: [String: Any] = keyPath.isEmpty ? ["password": password] : ["key": ["path": keyPath, "passphrase": passphrase]]
        return ["host": host.trimmingCharacters(in: .whitespaces), "port": Int(port) ?? 22, "user": user, "auth": auth]
    }

    var canSubmit: Bool { !host.isEmpty && !user.isEmpty && (!password.isEmpty || !keyPath.isEmpty) }

    private func go<T: Decodable>(_ work: Work, _ method: String, _ params: [String: Any]?, _ store: Store, back: Step, _ done: (T) -> Void) async {
        error = nil; progress = nil
        withAnimation(Motion.spring) { step = .busy(work) }
        do {
            let data = try await store.backend.call(method, params)
            let value = try JSONDecoder().decode(T.self, from: data)
            withAnimation(Motion.spring) { done(value) }
        } catch {
            withAnimation(Motion.spring) {
                step = back
                self.error = cancelling ? nil : error.localizedDescription
                cancelling = false
            }
        }
    }

    private func reply(_ r: ServerReply, _ store: Store) {
        switch r {
        case .ready(let plan): step = .plan(plan)
        case .newPassword: step = .newPassword
        case .keyLocked: step = .keyLocked; if !passphrase.isEmpty { error = "Пароль от ключа не подошёл" }
        case .keyChanged(let f): step = .keyChanged(f)
        case .removed(let a): store.apply(a, "Прокси убран с сервера"); step = .done("Прокси убран с сервера")
        }
    }

    func connect(_ store: Store, trust: String? = nil) async {
        if let trust { trusted = trust }
        var params: [String: Any] = ["login": login]
        if let trusted { params["trusted"] = trusted }
        if let removing { params["id"] = removing.id }
        await go(removing == nil ? .connect : .remove, removing == nil ? "server_connect" : "server_remove", params, store, back: .login) { (r: ServerReply) in reply(r, store) }
    }

    func newPassword(_ store: Store) async {
        await go(.connect, "server_new_password", ["password": fresh], store, back: .newPassword) { (r: ServerReply) in reply(r, store) }
    }

    func install(_ store: Store, _ plan: ServerReply.Plan) async {
        await go(.install, "server_install", nil, store, back: .plan(plan)) { (r: ServerDone) in finish(r, store) }
    }

    func check(_ store: Store, port: Int) async {
        await go(.check, "server_check", nil, store, back: .portClosed(port)) { (r: ServerDone) in
            if case .portClosed(let p) = r { error = "Порт \(p) всё ещё закрыт" }
            finish(r, store)
        }
    }

    private func finish(_ r: ServerDone, _ store: Store) {
        switch r {
        case .works(let a): store.apply(a, "Прокси на вашем сервере добавлен"); step = .done("Прокси на вашем сервере добавлен")
        case .portClosed(let p): step = .portClosed(p)
        case .slowed: step = .slowed
        }
    }

    func cancel(_ store: Store, undo: Bool) {
        cancelling = true
        store.send("server_cancel", ["undo": undo])
    }

    func close(_ store: Store) {
        // a running step goes on in the background (backend keeps it); otherwise drop the SSH login
        if case .busy = step { return }
        store.send("server_release")
        reset()
    }
}

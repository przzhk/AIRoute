import Foundation

/// JSON-lines client over the backend's stdio (docs/mac/ipc.md). All callbacks arrive on the main queue.
final class Backend {
    struct RPCError: LocalizedError { let code, message: String; var errorDescription: String? { message } }

    var onEvent: (String, Data) -> Void = { _, _ in }
    /// `crashed` is true for a signal death, whose number must not be read as an exit code.
    var onExit: (_ code: Int32, _ crashed: Bool) -> Void = { _, _ in }

    let url: URL
    let demo: Bool
    private var process: Process?
    private var input: FileHandle?
    private var buffer = Data()
    private var waiting: [Int: CheckedContinuation<Data, Error>] = [:]
    private var next = 0

    init(url: URL, demo: Bool) { self.url = url; self.demo = demo }

    var running: Bool { process?.isRunning == true }

    func start() throws {
        signal(SIGPIPE, SIG_IGN)
        let p = Process(), stdin = Pipe(), stdout = Pipe(), stderr = Pipe()
        p.executableURL = url
        p.arguments = demo ? ["--demo"] : []
        p.standardInput = stdin; p.standardOutput = stdout; p.standardError = stderr
        // stderr is free-form log text: drain it so the pipe never fills
        stderr.fileHandleForReading.readabilityHandler = { h in if h.availableData.isEmpty { h.readabilityHandler = nil } }
        buffer = Data()
        stdout.fileHandleForReading.readabilityHandler = { [weak self] h in
            let chunk = h.availableData
            if chunk.isEmpty { h.readabilityHandler = nil; return }
            DispatchQueue.main.async { self?.consume(chunk, from: p) }
        }
        p.terminationHandler = { [weak self] p in
            DispatchQueue.main.async {
                guard let self, self.process === p else { return }
                self.process = nil; self.input = nil
                let pending = self.waiting; self.waiting = [:]
                pending.values.forEach { $0.resume(throwing: RPCError(code: "gone", message: "Фоновая служба AIRoute остановилась")) }
                self.onExit(p.terminationStatus, p.terminationReason == .uncaughtSignal)
            }
        }
        try p.run()
        process = p
        input = stdin.fileHandleForWriting
    }

    private func consume(_ chunk: Data, from p: Process) {
        guard process === p else { return }
        buffer.append(chunk)
        while let nl = buffer.firstIndex(of: 0x0A) {
            let line = buffer.subdata(in: buffer.startIndex..<nl)
            buffer.removeSubrange(buffer.startIndex...nl)
            route(line)
        }
    }

    private func route(_ line: Data) {
        guard let obj = try? JSONSerialization.jsonObject(with: line) as? [String: Any], let type = obj["type"] as? String else { return }
        func part(_ key: String) -> Data {
            (try? JSONSerialization.data(withJSONObject: obj[key] ?? NSNull(), options: .fragmentsAllowed)) ?? Data("null".utf8)
        }
        if type == "event", let name = obj["event"] as? String {
            onEvent(name, part("data"))
        } else if type == "response", let id = obj["id"] as? Int, let c = waiting.removeValue(forKey: id) {
            if obj["ok"] as? Bool == true {
                c.resume(returning: part("result"))
            } else {
                let e = obj["error"] as? [String: Any]
                c.resume(throwing: RPCError(code: e?["code"] as? String ?? "failed", message: e?["message"] as? String ?? "Не получилось"))
            }
        }
    }

    @MainActor
    func call(_ method: String, _ params: [String: Any]? = nil) async throws -> Data {
        guard let input, running else { throw RPCError(code: "gone", message: "Фоновая служба AIRoute не запущена") }
        next += 1
        let id = next
        var req: [String: Any] = ["type": "request", "id": id, "method": method]
        if let params { req["params"] = params }
        var line = try JSONSerialization.data(withJSONObject: req)
        line.append(0x0A)
        return try await withCheckedThrowingContinuation { c in
            waiting[id] = c
            do { try input.write(contentsOf: line) }
            catch { waiting.removeValue(forKey: id)?.resume(throwing: error) }
        }
    }

    /// ipc.md section 4: `shutdown`, wait up to 10 s, then SIGTERM. Closing stdin would count as a crash and
    /// leave AI sites blocked; never SIGKILL. Returns what the backend could not restore.
    @MainActor
    func stop() async -> [String] {
        guard let p = process else { return [] }
        onExit = { _, _ in }
        struct Left: Decodable { var left: [String] }
        let answer = Task { @MainActor () -> [String] in
            guard let data = try? await self.call("shutdown") else { return [] }
            return (try? JSONDecoder().decode(Left.self, from: data))?.left ?? []
        }
        for step in 0..<150 where p.isRunning {
            if step == 100 { p.terminate() }
            try? await Task.sleep(nanoseconds: 100_000_000)
        }
        // still alive: leave it to finish on its own rather than wait for an answer that may never come
        return p.isRunning ? [] : await answer.value
    }

    /// `airoute-backend release`: restores the system settings and so lifts the AI block. Only ever run from a
    /// button the user pressed. Never run in demo mode. Returns false if something was left.
    func release() async -> Bool {
        guard !demo else { return true }
        let url = url
        return await Task.detached {
            let p = Process()
            p.executableURL = url
            p.arguments = ["release"]
            do { try p.run() } catch { return false }
            p.waitUntilExit()
            return p.terminationStatus == 0
        }.value
    }
}

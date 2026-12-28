import Foundation

/// `AIRoute --self-check docs/mac/sample-events.jsonl`: decodes every fixture line with the app's models.
/// Stands in for XCTest, which Command Line Tools do not ship.
enum SelfCheck {
    static func run(path: String) -> Int32 {
        guard let text = try? String(contentsOfFile: path, encoding: .utf8) else { print("cannot read \(path)"); return 1 }
        var methods: [Int: String] = [:]
        var checked = 0, failed = 0
        func dec<T: Decodable>(_ t: T.Type, _ d: Data) throws { _ = try JSONDecoder().decode(t, from: d) }
        for (n, line) in text.split(separator: "\n").enumerated() {
            do {
                guard let o = try JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any], let type = o["type"] as? String else { continue }
                func part(_ k: String) throws -> Data { try JSONSerialization.data(withJSONObject: o[k] ?? NSNull(), options: .fragmentsAllowed) }
                switch type {
                case "request":
                    if let id = o["id"] as? Int { methods[id] = o["method"] as? String }
                case "event":
                    let d = try part("data")
                    switch o["event"] as? String ?? "" {
                    case "hello": try dec(HelloEvent.self, d)
                    case "state": try dec(CoreState.self, d)
                    case "stats": try dec(Stats.self, d)
                    case "latency": try dec(LatencyPoint.self, d)
                    case "link_event": try dec(LinkEvent.self, d)
                    case "install": try dec(InstallProgress.self, d)
                    case "server": try dec(ServerProgress.self, d)
                    case "notify": try dec(Notice.self, d)
                    case "fatal": try dec(Fatal.self, d)
                    default: break
                    }
                    checked += 1
                case "response":
                    guard o["ok"] as? Bool == true, let id = o["id"] as? Int, let m = methods[id] else { continue }
                    let d = try part("result")
                    switch m {
                    case "hello": try dec(HelloResult.self, d)
                    case "get_state": try dec(CoreState.self, d)
                    case "add_proxy", "update_proxy", "remove_proxy", "set_active", "move_proxy", "set_option", "set_extra_domains", "turn_off", "import_settings", "release_frozen", "server_forget": try dec(Applied.self, d)
                    case "run_checks": try dec([CheckItem].self, d)
                    case "get_stats": try dec(Stats.self, d)
                    case "get_latency": try dec([LatencyPoint].self, d)
                    case "get_events": try dec([LinkEvent].self, d)
                    case "get_reputation", "check_reputation", "set_reputation_key": try dec(Reputation.self, d)
                    case "route_of": try dec(RouteOf.self, d)
                    case "app_offers": try dec([AppOffer].self, d)
                    case "get_installed_apps": try dec([String: Bool].self, d)
                    case "get_app_icons": try dec([String: String].self, d)
                    case "server_connect", "server_new_password", "server_remove": try dec(ServerReply.self, d)
                    case "server_install", "server_check": try dec(ServerDone.self, d)
                    default: break
                    }
                    checked += 1
                default: break
                }
            } catch {
                failed += 1
                print("line \(n + 1): \(error)")
            }
        }
        print("self-check: \(checked) messages decoded, \(failed) failed")
        return failed == 0 && checked > 0 ? 0 : 1
    }
}

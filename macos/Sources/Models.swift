import Foundation

// Codable mirrors of contract/ (docs/mac/ipc.md section 8). Unknown keys are ignored.

struct ProxyView: Codable, Identifiable, Equatable {
    var id, name, scheme, display: String
    var active, incomplete: Bool
}
struct Group: Codable, Identifiable, Equatable {
    var id, name, hint: String
    var domains: [String]
}
struct AppView: Codable, Identifiable, Equatable {
    var id: String
    var name: String
    var running: Bool
}
enum LinkPhase: String, Codable {
    case off, starting, online, checking, reconnecting, offline, blocked
}
struct LinkView: Codable, Equatable {
    var phase: LinkPhase
    var since: Int64
    var reason: String
    var nextTryAt: Int64?
    var onBackup: Bool
}
struct FrozenView: Codable, Equatable { var id: String; var name: String; var processes: Int }
struct GuardView: Codable, Equatable {
    var protect, freeze, released: Bool
    var frozen: [FrozenView]
}
struct ToolView: Codable, Equatable { var installed, connected, running: Bool }
struct ToolsView: Codable, Equatable { var claudeCode, codexCli: ToolView }
struct ServerView: Codable, Identifiable, Equatable {
    var id, host: String
    var port: Int
    var user: String
    var proxies: [String]
}
struct CoreState: Codable, Equatable {
    var revision: Int64
    var proxies: [ProxyView]
    var active: String?
    var home: String?
    var failover: Bool
    var relayPort: Int
    var relayError: String
    var applyErrors: [String]
    var on: Bool
    var onSince: Int64
    var antigravity, antigravityInstalled, envVars, autostart: Bool
    var autoCheckMin: Int
    var notify: Bool
    var theme: String
    var setupDone: Bool
    var groups: [Group]
    var groupsOn: [String: Bool]
    var presets: [Group]
    var presetsOn: [String: Bool]
    var extraDomains: String
    var domains: [String]
    var apps: [AppView]
    var stale: [String]
    var country, ip, version: String
    var link: LinkView
    var guardState: GuardView
    var tools: ToolsView
    var servers: [ServerView]
    var lastUpdateCheck: Int64?

    enum CodingKeys: String, CodingKey {
        case revision, proxies, active, home, failover, relayPort, relayError, applyErrors, on, onSince, antigravity, antigravityInstalled, envVars, autostart, autoCheckMin, notify, theme, setupDone, groups, groupsOn, presets, presetsOn, extraDomains, domains, apps, stale, country, ip, version, link, tools, servers, lastUpdateCheck
        case guardState = "guard"
    }
}

struct Applied: Codable { var state: CoreState; var msgs: [String]; var errors: [String] }

struct CheckItem: Codable, Identifiable, Equatable {
    var id, name, status, text: String
    var ms: Int64?
}
struct HostStat: Codable, Equatable { var host: String; var up, down, conns, errors: Int64 }
struct ConnLog: Codable, Equatable { var ts: Int64; var host, via: String; var up, down, ms: Int64; var error: String? }
struct Stats: Codable, Equatable {
    var active, totalUp, totalDown: Int64
    var hosts: [HostStat]
    var log: [ConnLog]
    enum CodingKeys: String, CodingKey { case active, hosts, log; case totalUp = "total_up", totalDown = "total_down" }
}
struct LatencyPoint: Codable, Equatable {
    var ts: Int64
    var ms: Int64?
    init(ts: Int64, ms: Int64?) { self.ts = ts; self.ms = ms }
    init(from d: Decoder) throws {
        var c = try d.unkeyedContainer()
        ts = try c.decode(Int64.self)
        ms = try c.decodeNil() ? nil : c.decode(Int64.self)
    }
    func encode(to e: Encoder) throws {
        var c = e.unkeyedContainer()
        try c.encode(ts)
        if let ms { try c.encode(ms) } else { try c.encodeNil() }
    }
}
struct RouteOf: Codable, Equatable { var host: String; var route: String; var group: String? }
struct LinkEvent: Codable, Equatable { var ts: Int64; var kind, text: String }
struct InstallProgress: Codable, Equatable { var target, stage: String; var percent: Int? }
struct AppOffer: Codable, Equatable { var id: String; var sizeMb: Int; var way: String; var store: Bool }
struct ServerProgress: Codable, Equatable { var step: String; var percent: Int? }
struct Notice: Codable { var title, body: String }
struct HelloEvent: Codable { var protocolVersion: Int; var version: String; var demo: Bool; var pid: Int
    enum CodingKeys: String, CodingKey { case version, demo, pid; case protocolVersion = "protocol" } }
struct HelloResult: Codable { var demo: Bool; var version: String; var state: CoreState }
struct Fatal: Codable { var code, message: String }

/// `server_connect`, `server_new_password`, `server_remove`: tagged by "kind", fields inline.
enum ServerReply: Decodable {
    case ready(Plan), newPassword, keyLocked, keyChanged(String), removed(Applied)
    struct Plan: Decodable, Equatable { var fingerprint, system, country: String; var port: Int; var installed: Bool; var notes: [String] }
    enum K: String, CodingKey { case kind, fingerprint }
    init(from d: Decoder) throws {
        let c = try d.container(keyedBy: K.self)
        switch try c.decode(String.self, forKey: .kind) {
        case "ready": self = .ready(try Plan(from: d))
        case "newPassword": self = .newPassword
        case "keyLocked": self = .keyLocked
        case "keyChanged": self = .keyChanged(try c.decode(String.self, forKey: .fingerprint))
        case "removed": self = .removed(try Applied(from: d))
        case let other: throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "kind \(other)")
        }
    }
}
enum ServerDone: Decodable {
    case works(Applied), portClosed(Int), slowed
    enum K: String, CodingKey { case kind, port }
    init(from d: Decoder) throws {
        let c = try d.container(keyedBy: K.self)
        switch try c.decode(String.self, forKey: .kind) {
        case "works": self = .works(try Applied(from: d))
        case "portClosed": self = .portClosed(try c.decode(Int.self, forKey: .port))
        case "slowed": self = .slowed
        case let other: throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "kind \(other)")
        }
    }
}

// MARK: reputation

/// "timeout" | {"http":403} | {"refused":"..."}
struct Gap: Decodable, Equatable {
    var code: String; var http: Int?; var refused: String?
    enum K: String, CodingKey { case http, refused }
    init(from d: Decoder) throws {
        if let s = try? d.singleValueContainer().decode(String.self) { code = s; return }
        let c = try d.container(keyedBy: K.self)
        http = try c.decodeIfPresent(Int.self, forKey: .http)
        refused = try c.decodeIfPresent(String.self, forKey: .refused)
        code = http != nil ? "http" : "refused"
    }
}
struct Network: Decodable, Equatable {
    var kind: String?
    var provider, asn, country: String
    var vpn, tor, proxy, hosting, compromised, scraper: Bool
    var `operator`: String
    var attacks: [Attack]
    var delisted: Bool
    struct Attack: Decodable, Equatable {
        var name: String; var count: Int
        init(from d: Decoder) throws { var c = try d.unkeyedContainer(); name = try c.decode(String.self); count = try c.decode(Int.self) }
    }
}
struct Forum: Decodable, Equatable { var times: Int; var last: Int64; var fresh, tor: Bool }
enum Finding: Decodable, Equatable {
    case clear, network(Network), forum(Forum), listed(Int), dropped(String), noData(Gap)
    enum K: String, CodingKey { case network, forum, listed, dropped, noData }
    init(from d: Decoder) throws {
        if let s = try? d.singleValueContainer().decode(String.self), s == "clear" { self = .clear; return }
        let c = try d.container(keyedBy: K.self)
        if let v = try c.decodeIfPresent(Network.self, forKey: .network) { self = .network(v) }
        else if let v = try c.decodeIfPresent(Forum.self, forKey: .forum) { self = .forum(v) }
        else if let v = try c.decodeIfPresent(Int.self, forKey: .listed) { self = .listed(v) }
        else if let v = try c.decodeIfPresent(String.self, forKey: .dropped) { self = .dropped(v) }
        else { self = .noData(try c.decode(Gap.self, forKey: .noData)) }
    }
    var warns: Bool {
        switch self {
        case .network(let n): n.compromised || !n.attacks.isEmpty
        case .forum(let f): f.fresh
        case .listed, .dropped: true
        default: false
        }
    }
}
struct SourceReport: Decodable, Equatable {
    var source: String
    var at, asked: Int64
    var finding: Finding
    var retry: Gap?
    var listDate: Int64?
}
struct AiReport: Decodable, Equatable { var at: Int64; var items: [CheckItem] }
struct Report: Decodable, Equatable { var ip: String; var sources: [SourceReport]; var ai: AiReport?; var againAt: Int64 }
struct Reputation: Decodable, Equatable { var report: Report?; var keyTail: String }

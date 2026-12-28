import SwiftUI

// Wording and verdicts ported from app/src (components/route/words.rs, kit/*), with Mac terms.

enum Tone { case good, busy, warn, danger, frost, idle
    var color: Color {
        switch self {
        case .good: Palette.good
        case .busy: Palette.accent
        case .warn: Palette.warn
        case .danger: Palette.danger
        case .frost: Palette.frost
        case .idle: Palette.text2
        }
    }
}

enum Words {
    static func list(_ items: [String]) -> String {
        guard items.count > 1 else { return items.first ?? "" }
        return items.dropLast().joined(separator: ", ") + " и " + items.last!
    }
    static func plural(_ n: Int, _ one: String, _ few: String, _ many: String) -> String {
        let a = n % 100, b = n % 10
        if (11...14).contains(a) { return many }
        if b == 1 { return one }
        return (2...4).contains(b) ? few : many
    }
    static func bytes(_ n: Int64) -> String {
        if n < 1024 { return "\(n) Б" }
        var v = Double(n) / 1024
        var units = ["КБ", "МБ", "ГБ", "ТБ"]
        while v >= 1024 && units.count > 1 { v /= 1024; units.removeFirst() }
        return String(format: v < 10 ? "%.1f %@" : "%.0f %@", v, units[0]).replacingOccurrences(of: ".", with: ",")
    }
    static func uptime(_ ms: Int64) -> String {
        let m = max(0, ms) / 60_000, h = m / 60, d = h / 24
        if d > 0 { return "\(d) д \(h % 24) ч" }
        if h > 0 { return String(format: "%lld ч %02lld мин", h, m % 60) }
        return m == 0 ? "меньше минуты" : "\(m) мин"
    }
    private static func date(_ ts: Int64) -> Date { Date(timeIntervalSince1970: Double(ts) / 1000) }
    static func when(_ ts: Int64) -> String {
        let f = DateFormatter(); f.locale = Locale(identifier: "ru_RU")
        f.dateFormat = "HH:mm"
        let time = f.string(from: date(ts))
        if Calendar.current.isDateInToday(date(ts)) { return "сегодня в \(time)" }
        if Calendar.current.isDateInYesterday(date(ts)) { return "вчера в \(time)" }
        f.dateFormat = "d MMMM"
        return "\(f.string(from: date(ts))) в \(time)"
    }
    static func clock(_ ts: Int64) -> String {
        let f = DateFormatter(); f.dateFormat = "HH:mm:ss"
        return f.string(from: date(ts))
    }
    static func country(_ code: String) -> String {
        code.isEmpty ? "" : (Locale(identifier: "ru_RU").localizedString(forRegionCode: code) ?? code)
    }
    static func flag(_ code: String) -> String {
        guard code.count == 2 else { return "" }
        return String(String.UnicodeScalarView(code.uppercased().unicodeScalars.compactMap { UnicodeScalar(127397 + $0.value) }))
    }
    static func every(_ m: Int) -> String {
        switch m {
        case 0: "только вручную"
        case 1: "каждую минуту"
        case 60: "раз в час"
        default: "\(plural(m, "каждую", "каждые", "каждые")) \(m) \(plural(m, "минуту", "минуты", "минут"))"
        }
    }

    static func stateWord(_ s: CoreState) -> String {
        if s.proxies.isEmpty { return "Нет прокси" }
        switch s.link.phase {
        case .off: return "Выключено"
        case .starting: return "Включаю"
        case .online: return "Включено"
        case .checking: return "Проверяю"
        case .reconnecting: return "Нет связи"
        case .offline: return "Нет сети"
        case .blocked: return s.country.isEmpty ? "Стоп" : "Стоп: \(Words.country(s.country))"
        }
    }

    static func tone(_ s: CoreState) -> Tone {
        if !s.guardState.frozen.isEmpty { return .frost }
        if s.proxies.isEmpty { return .idle }
        switch s.link.phase {
        case .off: return .idle
        case .starting, .checking: return .busy
        case .online: return .good
        case .reconnecting, .offline: return .warn
        case .blocked: return .danger
        }
    }

    static func explain(_ s: CoreState) -> String {
        let closed = s.guardState.released ? ". Программы работают, но ИИ-сервисы закрыты" : ""
        let reason = s.link.reason.trimmingCharacters(in: CharacterSet(charactersIn: ". "))
        let proxy = s.proxies.first { $0.id == s.active }?.name ?? ""
        switch s.link.phase {
        case .off:
            let open = s.apps.filter(\.running).map(\.name)
            if open.isEmpty { return "ИИ-программы выходят в сеть с вашим настоящим адресом" }
            return "\(list(open)) \(open.count > 1 ? "выходят" : "выходит") в сеть с вашим настоящим адресом"
        case .online:
            if let home = s.proxies.first(where: { $0.id == s.home }), s.link.onBackup { return "Работает запасной: «\(home.name)» не отвечает" }
            return reason
        case .starting, .checking: return reason
        case .reconnecting:
            return (reason.isEmpty || reason == "Прокси не отвечает" ? "«\(proxy)» не отвечает" : reason) + closed
        case .offline: return "Проверьте Wi-Fi или кабель. Прокси подключится сам" + closed
        case .blocked:
            if s.guardState.released { return "Прокси вышел в закрытой стране. Программы работают, но ИИ-сервисы закрыты" }
            return s.guardState.protect ? "Прокси вышел в закрытой стране. ИИ-сервисы закрыты" : "Прокси вышел в закрытой стране"
        }
    }

    /// Status of an AI app in the route picture.
    static func app(_ a: AppView, _ s: CoreState, installed: Bool) -> (Tone, String) {
        if s.guardState.frozen.contains(where: { $0.id == a.id }) { return (.frost, "Заморожен") }
        if s.link.phase == .off || !s.on { return (.idle, "Напрямую") }
        if !installed { return (.idle, "Сайт в браузере") }
        if s.stale.contains(a.id) { return (.warn, "Нужен перезапуск") }
        if !a.running { return (.idle, "Не запущен") }
        switch s.link.phase {
        case .online: return (.good, "Работает")
        case .starting, .checking: return (.busy, "Ждёт проверки")
        default: return (.warn, "Нет связи")
        }
    }

    static func stage(_ p: InstallProgress) -> String {
        switch p.stage {
        case "prepare": "Готовлю установку"
        case "download": p.percent.map { "Скачиваю: \($0) %" } ?? "Скачиваю"
        case "wait": "Жду, пока закончится другая установка"
        case "install": "Устанавливаю"
        default: "Подключаю к прокси"
        }
    }

    static func netKind(_ k: String?) -> String {
        switch k {
        case "residential": "Домашний адрес"
        case "wireless": "Мобильная сеть"
        case "hosting": "Датацентр"
        case "business": "Сеть компании"
        default: "Тип сети неизвестен"
        }
    }
    static func gap(_ g: Gap) -> String {
        switch g.code {
        case "timeout": "не ответил вовремя"
        case "unreachable": "не достучаться через прокси"
        case "http": "ответил кодом \(g.http ?? 0)"
        case "limit": "суточный лимит запросов исчерпан"
        case "refused": "отказал: «\(g.refused ?? "")»"
        case "selfTest": "список не прошёл проверку на пробных адресах"
        default: "ответ не разобрать"
        }
    }
    static func finding(_ e: SourceReport) -> (String, Tone) {
        switch e.finding {
        case .noData(let g): return ("Нет данных: \(gap(g))", .idle)
        case .clear:
            return (e.source == "stopforumspam" ? "Жалоб нет" : e.source == "drop" ? "Сеть не в списке преступных сетей" : "Не в списке", .good)
        case .forum(let f):
            return ("Жалобы на спам: \(f.times) \(plural(f.times, "раз", "раза", "раз"))\(f.fresh ? "" : ". Запись давняя")\(f.tor ? ". Отмечен как выход Tor" : "")", f.fresh ? .warn : .idle)
        case .listed: return (e.source == "dronebl" ? "В списке DroneBL" : "В списке: недавно рассылали спам", .warn)
        case .dropped(let cidr): return ("Вся сеть этого адреса (\(cidr)) в списке преступных сетей", .danger)
        case .network(let n):
            if e.finding.warns { return ("Замечена вредоносная активность: " + (n.compromised ? "адрес взломан или заражён" : list(n.attacks.map { attack($0.name) })), .warn) }
            var parts = [netKind(n.kind)]
            if !n.provider.isEmpty { parts.append(n.provider) }
            if !n.country.isEmpty { parts.append(country(n.country)) }
            let marks = [(n.vpn, "VPN"), (n.proxy, "прокси"), (n.tor, "выход Tor"), (n.scraper, "сбор данных с сайтов")].filter(\.0).map(\.1)
            if !marks.isEmpty { parts.append("Пометки: " + list(marks)) }
            return (parts.joined(separator: " · "), .good)
        }
    }
    static func attack(_ name: String) -> String {
        ["login_attempt": "попытки входа", "registration_attempt": "попытки регистрации", "comment_spam": "спам в комментариях"][name] ?? name
    }
    static func source(_ s: String) -> String {
        ["proxycheck": "proxycheck.io", "stopforumspam": "StopForumSpam", "dronebl": "DroneBL", "spamcop": "SpamCop", "drop": "Spamhaus DROP"][s] ?? s
    }
    static func ai(_ item: CheckItem) -> (String, Tone) {
        if item.status == "fail" && item.ms != nil { return ("не пускает", .warn) }
        switch item.status {
        case "ok": return ("отвечает", .good)
        case "unknown": return ("без браузера не проверить", .idle)
        default: return ("не достучаться через прокси", .idle)
        }
    }
}

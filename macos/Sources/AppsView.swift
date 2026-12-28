import SwiftUI

struct AppsView: View {
    var store: Store
    @State private var probe = ""
    @State private var route: RouteOf?
    @State private var expanded: String?

    var body: some View {
        if let s = store.state {
            Page(title: "Программы") {
                GlassEffectContainer(spacing: 8) {
                    HStack(spacing: 8) {
                        Button { store.sheet = .ownDomains } label: { Label("Свои адреса", systemImage: "list.bullet") }.quiet()
                        Button { store.sheet = .traffic } label: {
                            let total = (store.stats?.totalUp ?? 0) + (store.stats?.totalDown ?? 0)
                            Label(total > 0 ? "Трафик \(Words.bytes(total))" : "Трафик", systemImage: "arrow.up.arrow.down")
                        }.quiet().help("Трафик с запуска и журнал соединений")
                        Menu {
                            Button("Обновить список", systemImage: "arrow.clockwise") { refresh() }
                            Button("Переменные HTTP_PROXY", systemImage: "globe") { store.sheet = .envVars }
                        } label: { Image(systemName: "ellipsis") }
                        .menuStyle(.button).quiet().menuIndicator(.hidden).accessibilityLabel("Ещё")
                    }.controlSize(.large).fixedSize()
                }
            } content: {
                if !s.on { Text("AIRoute выключен: пока всё идёт напрямую").foregroundStyle(Palette.text2) }
                probeField
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 330), spacing: 14, alignment: .top)], spacing: 14) {
                    ForEach(s.apps) { appCard($0, s) }
                    toolCard("claudeCode", "Claude Code", s.tools.claudeCode, s)
                    toolCard("codexCli", "Codex CLI", s.tools.codexCli, s)
                }
                SectionTitle("Сервисы").padding(.top, 6)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 240), spacing: 12, alignment: .top)], spacing: 12) {
                    ForEach(s.groups) { service($0, "group:\($0.id)", s.groupsOn[$0.id] ?? false) }
                    ForEach(s.presets) { service($0, "preset:\($0.id)", s.presetsOn[$0.id] ?? false) }
                }
            }
        }
    }

    private var probeField: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").foregroundStyle(Palette.text2)
                TextField("Куда идёт адрес? Например, claude.ai", text: $probe)
                    .textFieldStyle(.plain).font(.title3)
                    .onSubmit { ask() }
                    .onChange(of: probe) { ask() }
                if !probe.isEmpty {
                    Button("Очистить", systemImage: "xmark.circle.fill") { probe = "" }.labelStyle(.iconOnly).buttonStyle(.plain).foregroundStyle(Palette.text2)
                }
            }
            .padding(.horizontal, 16).padding(.vertical, 11)
            .tideGlass(Capsule(), interactive: true)
            if let route, !probe.isEmpty {
                let v = verdict(route)
                HStack(spacing: 10) {
                    Pill(text: v.0, tone: v.1)
                    Text(v.2).foregroundStyle(Palette.text)
                    Spacer()
                    if route.route == "direct" && route.group == nil {
                        Button("Пустить через прокси", systemImage: "plus") { addDomain(route.host) }.prominent()
                    }
                }.card(12)
            }
        }
    }

    private func verdict(_ r: RouteOf) -> (String, Tone, String) {
        guard let s = store.state else { return ("", .idle, "") }
        switch r.route {
        case "blocked":
            return s.on ? ("Не открывается", .danger, "Это слежка или реклама, AIRoute её не пропускает")
                : ("Идёт напрямую", .idle, "AIRoute выключен. Это слежка или реклама: после включения не откроется")
        case "direct":
            let off = (s.groups + s.presets).first { $0.id == r.group }?.name
            return ("Идёт напрямую", .idle, off.map { "Сайт видит ваш настоящий адрес. Список «\($0)» выключен" } ?? "Сайт видит ваш настоящий адрес")
        default:
            if !s.on { return ("Идёт напрямую", .idle, "AIRoute выключен. После включения пойдёт через прокси") }
            switch s.link.phase {
            case .online: return ("Идёт через прокси", .good, "Сайт видит адрес прокси")
            case .starting, .checking: return ("Подключается", .idle, "Пойдёт через прокси, как только проверим связь")
            case .blocked where !s.guardState.protect: return ("Идёт через прокси", .danger, "Прокси в закрытой стране, а защита выключена")
            default: return ("Сейчас закрыт", .danger, "Связи с прокси нет, а напрямую он не выйдет")
            }
        }
    }

    private func ask() {
        let address = probe.trimmingCharacters(in: .whitespaces)
        guard !address.isEmpty else { route = nil; return }
        Task {
            let r: RouteOf? = await store.request("route_of", ["address": address], quiet: true)
            if address == probe.trimmingCharacters(in: .whitespaces) { route = r }
        }
    }

    private func addDomain(_ host: String) {
        let text = [store.state?.extraDomains ?? "", host].filter { !$0.isEmpty }.joined(separator: "\n")
        Task { await store.change("set_extra_domains", ["text": text], done: "Свои адреса сохранены"); ask() }
    }

    private func refresh() {
        Task {
            store.installed = await store.request("get_installed_apps") ?? store.installed
            store.send("check_programs")
            store.toast("Список программ обновлён")
        }
    }

    private func appCard(_ a: AppView, _ s: CoreState) -> some View {
        let here = store.installed[a.id] ?? true
        let job = store.installs[a.id]
        let (tone, status) = here ? Words.app(a, s, installed: true) : (.idle, "Не установлен")
        // the list that routes this program: groups and presets have their own ids
        let list = a.id == "chatgpt" ? "openai" : a.id
        let group = s.groups.contains { $0.id == list }
        let chosen: Bool? = group ? s.groupsOn[list] ?? false : s.presets.contains { $0.id == list } ? s.presetsOn[list] ?? false : nil
        let option = "\(group ? "group" : "preset"):\(list)"
        let bytes = (store.stats?.hosts ?? []).filter { h in
            (s.groups + s.presets).first { $0.id == list }?.domains.contains { h.host == $0 || h.host.hasSuffix("." + $0) } ?? false
        }.reduce(Int64(0)) { $0 + $1.up + $1.down }
        return VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                AppMark(id: a.id, icon: store.icons[a.id], size: 44)
                VStack(alignment: .leading, spacing: 3) {
                    Text(a.name).font(.system(.title3, design: .rounded).weight(.semibold))
                    Pill(text: status, tone: tone)
                }
                Spacer()
                if let chosen {
                    Toggle("\(a.name) через прокси", isOn: Binding(get: { chosen }, set: { store.set(option, $0) }))
                        .labelsHidden().toggleStyle(.switch).tint(Palette.accent)
                }
            }
            if let job { installView(a.id, job) }
            HStack {
                if !here && job == nil {
                    Button(installTitle(a.id)) {
                        if store.offers[a.id]?.way == "page" { store.send("open_download_page", ["app": a.id]) } else { store.install(a.id) }
                    }.prominent().disabled(!(s.on && s.link.phase == .online))
                    .help(s.on && s.link.phase == .online ? "Скачаю и сразу подключу к прокси" : s.on ? "Чтобы установить, дождитесь связи" : "Чтобы установить, включите AIRoute")
                } else if here {
                    Button(a.running ? "Перезапустить" : "Запустить") {
                        if a.running { store.restart(a) } else { store.appAction("launch_app", a.id) }
                    }.buttonStyle(.bordered)
                }
                Spacer()
                if bytes > 0 { Text(Words.bytes(bytes)).font(.callout.monospacedDigit()).foregroundStyle(Palette.text2).help("Трафик с запуска AIRoute") }
                Button(expanded == a.id ? "Свернуть" : "Подробнее") { withAnimation(Motion.spring) { expanded = expanded == a.id ? nil : a.id } }
                    .buttonStyle(.link).tint(Palette.accent)
            }
            if expanded == a.id { details(a, s) }
        }
        .card()
    }

    @ViewBuilder private func details(_ a: AppView, _ s: CoreState) -> some View {
        Divider()
        Text(a.running ? "Программа открыта" : "Программа закрыта").foregroundStyle(Palette.text2)
        if a.id == "chatgpt" { note("Голосовой режим", "Обычно идёт по UDP, мимо HTTP-прокси") }
        if a.id == "cursor" { note("Плагины и HTTP MCP", "По сообщениям пользователей, загрузка плагинов через git и HTTP MCP идут мимо прокси") }
        if a.id == "antigravity" {
            Toggle(isOn: store.option("antigravity") { $0.antigravity }) {
                Text("Прокси в Antigravity IDE")
                Text(s.antigravityInstalled ? "Прокси запишется в настройку http.proxy редактора: он нужен для входа и агента" : "Редактор не найден на этом компьютере")
                    .font(.caption).foregroundStyle(Palette.text2)
            }.toggleStyle(.switch).tint(Palette.accent).disabled(!s.antigravityInstalled)
        }
        if let g = (s.groups + s.presets).first(where: { $0.id == (a.id == "chatgpt" ? "openai" : a.id) }) {
            Text(g.domains.joined(separator: "  ")).font(.caption.monospaced()).foregroundStyle(Palette.text2).textSelection(.enabled)
        }
    }

    private func note(_ title: String, _ text: String) -> some View {
        VStack(alignment: .leading) {
            Text(title).fontWeight(.medium)
            Text(text).font(.callout).foregroundStyle(Palette.text2)
        }
    }

    private func installTitle(_ id: String) -> String {
        guard let o = store.offers[id] else { return "Установить" }
        return o.way == "page" ? "Открыть страницу загрузки" : "Установить (\(o.sizeMb) МБ)"
    }

    @ViewBuilder private func installView(_ target: String, _ job: InstallJob) -> some View {
        switch job {
        case .running(let p):
            VStack(alignment: .leading, spacing: 5) {
                if let pct = p.percent { ProgressView(value: Double(pct), total: 100) } else { ProgressView().progressViewStyle(.linear) }
                HStack {
                    Text(Words.stage(p)).font(.callout).foregroundStyle(Palette.text2)
                    Spacer()
                    Button("Отменить") { store.send("cancel_install", ["tool": target]) }.buttonStyle(.link)
                }
            }.tint(Palette.accent)
        case .failed(let message):
            VStack(alignment: .leading, spacing: 5) {
                Text(message).foregroundStyle(Palette.danger)
                HStack {
                    Button("Попробовать снова") { store.install(target) }.buttonStyle(.bordered)
                    Button("Открыть журнал") { store.send("open_log") }.buttonStyle(.link)
                }
            }
        }
    }

    private func toolCard(_ id: String, _ name: String, _ tool: ToolView, _ s: CoreState) -> some View {
        let job = store.installs[id]
        let (tone, status, hint): (Tone, String, String) =
            !tool.installed ? (.idle, "Не установлен", "Помощник в терминале") :
            tool.running && !tool.connected && s.on ? (.warn, "Открыт сейчас", "Откройте заново, чтобы пошёл через прокси") :
            tool.connected ? (.good, "Подключён", "Помощник в терминале") :
            !s.on ? (.idle, "Установлен", "Подключится вместе с AIRoute") : (.warn, "Не подключён", "Выключите и снова включите AIRoute")
        return VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                AppMark(id: id, icon: nil, size: 44)
                VStack(alignment: .leading, spacing: 3) {
                    Text(name).font(.system(.title3, design: .rounded).weight(.semibold))
                    Pill(text: status, tone: tone)
                }
                Spacer()
                Image(systemName: "terminal").foregroundStyle(Palette.text2)
            }
            Text(hint).font(.callout).foregroundStyle(Palette.text2)
            if let job { installView(id, job) }
            else if !tool.installed {
                Button("Установить") { store.install(id) }.prominent().disabled(!(s.on && s.link.phase == .online))
            }
        }
        .card()
    }

    private func service(_ g: Group, _ option: String, _ on: Bool) -> some View {
        HStack(alignment: .top) {
            VStack(alignment: .leading, spacing: 3) {
                Text(g.name).fontWeight(.semibold)
                Text(g.hint).font(.caption).foregroundStyle(Palette.text2).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            Toggle("\(g.name) через прокси", isOn: Binding(get: { on }, set: { store.set(option, $0) }))
                .labelsHidden().toggleStyle(.switch).controlSize(.small).tint(Palette.accent)
        }
        .frame(maxHeight: .infinity, alignment: .top)
        .card(14)
        .help(g.domains.joined(separator: "\n"))
    }
}

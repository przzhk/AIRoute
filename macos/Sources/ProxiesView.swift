import SwiftUI

struct ProxiesView: View {
    var store: Store

    var body: some View {
        if let s = store.state {
            Page(title: "Прокси") {
                GlassEffectContainer(spacing: 8) {
                    HStack(spacing: 8) {
                        Button { s.proxies.forEach { store.ping($0.id) } } label: { Label("Проверить все", systemImage: "arrow.clockwise") }.quiet()
                        Button { store.sheet = .addProxy } label: { Label("Добавить", systemImage: "plus") }.prominent()
                    }.controlSize(.large)
                }
            } content: {
                if store.server.step != .login && store.sheet != .server {
                    HStack {
                        Label("Настройка сервера ждёт вас", systemImage: "server.rack")
                        Spacer()
                        Button("Открыть") { store.sheet = .server }.quiet()
                    }.card(14, tint: Palette.accent)
                }
                if let active = s.proxies.first(where: \.active) { now(active, s) }
                let spare = s.proxies.filter { !$0.active }
                if spare.isEmpty {
                    Text(s.proxies.isEmpty ? "Прокси пока нет" : "Добавьте второй прокси: AIRoute перейдёт на него, если этот перестанет отвечать")
                        .foregroundStyle(Palette.text2).card()
                } else {
                    VStack(alignment: .leading, spacing: 0) {
                        HStack {
                            SectionTitle("Запасные")
                            Spacer()
                            Text("Переходить на запасной").foregroundStyle(Palette.text2)
                                .help("Если прокси не ответит, AIRoute возьмёт следующий по порядку и пришлёт уведомление")
                            Toggle("Переходить на запасной", isOn: store.option("failover") { $0.failover })
                                .labelsHidden().toggleStyle(.switch).tint(Palette.accent)
                        }
                        .padding(.bottom, 8)
                        ForEach(spare) { p in
                            Divider()
                            row(p, s)
                        }
                    }
                    .card()
                }
            }
        }
    }

    private func now(_ p: ProxyView, _ s: CoreState) -> some View {
        let tone = Words.tone(s)
        let status: String = switch s.link.phase {
        case .off: "Выключено"
        case .starting, .checking: "Проверяю"
        case .reconnecting: "Не отвечает"
        case .offline: "Нет интернета"
        case .blocked: "\(Words.country(s.country)): " + (s.guardState.protect ? "ИИ-сервисы закрыты" : "закрытая страна")
        case .online: s.proxies.first { $0.id == s.home && s.link.onBackup }.map { "Временно вместо «\($0.name)»" } ?? Words.country(s.country)
        }
        return VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .top, spacing: 14) {
                Text(s.country.isEmpty ? "🌐" : Words.flag(s.country)).font(.system(size: 40))
                    .frame(width: 66, height: 66).tideGlass(Circle(), tint: tone.color.opacity(0.2))
                VStack(alignment: .leading, spacing: 3) {
                    Text("Сейчас работает").font(.caption.weight(.semibold)).foregroundStyle(Palette.text2)
                    Text(p.name).font(.system(.title, design: .rounded).weight(.bold))
                    Text(p.display).font(.callout.monospaced()).foregroundStyle(Palette.text2)
                        .lineLimit(1).truncationMode(.middle).textSelection(.enabled)
                }
                Spacer()
                VStack(alignment: .trailing, spacing: 6) {
                    Pill(text: status, tone: tone)
                    Group_ {
                        if case .ok(let ms)? = store.pings[p.id] { Text("\(ms) мс") }
                        else if s.link.phase == .online, let ms = store.latency.last?.ms { Text("\(ms) мс") }
                        else { Text(" ") }
                    }
                    .font(.system(size: 22, weight: .semibold, design: .rounded).monospacedDigit())
                }
            }
            if !s.ip.isEmpty {
                HStack {
                    Text("IP выхода").foregroundStyle(Palette.text2)
                    Text(s.ip).monospaced().textSelection(.enabled)
                    CopyButton(text: s.ip, label: "Скопировать адрес")
                }.font(.callout)
            }
            if p.incomplete { Text("Загружен без пароля: удалите и добавьте заново").foregroundStyle(Palette.warn) }
            HStack {
                Button { store.sheet = .reputation } label: {
                    Label("Репутация адреса: \(reputationLine.0)", systemImage: "checkmark.shield")
                }.quiet()
                Spacer()
                menu(p, s)
            }
        }
        .card(20, tint: tone == .idle ? nil : tone.color)
    }

    private var reputationLine: (String, Tone) {
        if store.reputationBusy { return ("проверяется…", .idle) }
        guard let r = store.reputation?.report else { return ("не проверялась", .idle) }
        let warns = r.sources.filter(\.finding.warns).count
        if warns > 0 { return ("\(warns) \(Words.plural(warns, "предупреждение", "предупреждения", "предупреждений"))", .warn) }
        return ("предупреждений нет", .good)
    }

    private func row(_ p: ProxyView, _ s: CoreState) -> some View {
        HStack(spacing: 12) {
            Image(systemName: s.servers.contains { $0.proxies.contains(p.id) } ? "server.rack" : "point.3.connected.trianglepath.dotted")
                .foregroundStyle(Palette.accent).frame(width: 22)
            VStack(alignment: .leading, spacing: 2) {
                Text(p.name).fontWeight(.semibold)
                Text(p.display).font(.caption.monospaced()).foregroundStyle(Palette.text2).lineLimit(1).truncationMode(.middle)
                if p.incomplete { Text("Загружен без пароля: удалите и добавьте заново").font(.caption).foregroundStyle(Palette.warn) }
            }
            Spacer()
            switch store.pings[p.id] {
            case .waiting?: ProgressView().controlSize(.small)
            case .ok(let ms)?: Text("\(ms) мс").monospacedDigit().foregroundStyle(Palette.text2)
            case .failed?: Text("Не отвечает").foregroundStyle(Palette.danger)
            case nil: EmptyView()
            }
            Button("Выбрать") { Task { await store.change("set_active", ["id": p.id]) } }.buttonStyle(.bordered)
                .accessibilityLabel("Выбрать «\(p.name)»")
            menu(p, s)
        }
        .padding(.vertical, 10)
    }

    private func menu(_ p: ProxyView, _ s: CoreState) -> some View {
        let spare = s.proxies.filter { !$0.active }
        let i = spare.firstIndex { $0.id == p.id }
        return Menu {
            Button("Проверить", systemImage: "arrow.clockwise") { store.ping(p.id) }
            Button("Переименовать", systemImage: "pencil") { rename(p) }
            if !p.active {
                Button("Выше", systemImage: "arrow.up") { move(p, up: true) }.disabled(i == 0)
                Button("Ниже", systemImage: "arrow.down") { move(p, up: false) }.disabled(i == spare.count - 1)
            }
            if let server = s.servers.first(where: { $0.proxies.contains(p.id) }) {
                Button("Убрать с сервера", systemImage: "server.rack") { store.server.reset(removing: server); store.sheet = .server }
            }
            Divider()
            Button("Удалить", systemImage: "trash", role: .destructive) {
                if store.confirm("Удалить прокси «\(p.name)»?", "Удалить") { Task { await store.change("remove_proxy", ["id": p.id]) } }
            }
        } label: { Image(systemName: "ellipsis.circle").font(.title3) }
        .menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden).fixedSize()
        .accessibilityLabel("Действия: \(p.name)")
    }

    private func move(_ p: ProxyView, up: Bool) {
        Task { await store.change("move_proxy", ["id": p.id, "up": up]) }
    }

    private func rename(_ p: ProxyView) {
        let alert = NSAlert()
        alert.messageText = "Название прокси"
        let field = NSTextField(string: p.name)
        field.frame = NSRect(x: 0, y: 0, width: 240, height: 24)
        alert.accessoryView = field
        alert.addButton(withTitle: "Сохранить")
        alert.addButton(withTitle: "Отмена")
        alert.window.initialFirstResponder = field
        if alert.runModal() == .alertFirstButtonReturn {
            Task { await store.change("update_proxy", ["id": p.id, "raw": "", "name": field.stringValue]) }
        }
    }
}

/// Type-erasing passthrough (`Group` is taken by the contract type).
struct Group_<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View { content }
}

struct CopyButton: View {
    var text: String
    var label: String
    @State private var done = false
    var body: some View {
        Button {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
            done = true
            Task { try? await Task.sleep(nanoseconds: 1_500_000_000); done = false }
        } label: { Image(systemName: done ? "checkmark" : "doc.on.doc").contentTransition(.symbolEffect(.replace)) }
        .buttonStyle(.plain).foregroundStyle(Palette.accent)
        .help(label).accessibilityLabel(done ? "Скопировано" : label)
    }
}

import SwiftUI
import Charts

struct HomeView: View {
    var store: Store
    @Namespace private var glassSpace

    var body: some View {
        if let s = store.state {
            if s.proxies.isEmpty { empty } else { dashboard(s) }
        }
    }

    private var empty: some View {
        VStack(spacing: 18) {
            Image(systemName: "water.waves").font(.system(size: 54, weight: .light)).foregroundStyle(Palette.accent)
                .frame(width: 130, height: 130).tideGlass(Circle())
            Text("Добавьте прокси").font(.system(size: 30, weight: .bold, design: .rounded))
            Text("Через него пойдут Claude, ChatGPT и другие ИИ-программы. Остальное будет работать как раньше")
                .multilineTextAlignment(.center).foregroundStyle(Palette.text2).frame(maxWidth: 420)
            GlassEffectContainer(spacing: 10) {
                HStack(spacing: 10) {
                    Button("Добавить прокси") { store.sheet = .addProxy }.prominent()
                    Button("Настроить свой сервер") { store.server.reset(); store.sheet = .server }.quiet()
                    Button("Быстрая настройка") { store.setupShown = true }.quiet()
                }.controlSize(.large)
            }
        }
        .padding(40).frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func dashboard(_ s: CoreState) -> some View {
        ScrollView {
            VStack(spacing: 18) {
                header(s)
                RouteStage(store: store, state: s)
                controls(s)
                callouts(s)
                if let checks = store.checks { ChecksCard(items: checks) { store.checks = nil } }
                HStack(alignment: .top, spacing: 16) {
                    latencyCard(s)
                    guardCard(s)
                }
                .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: 820)
            .padding(.horizontal, 28).padding(.top, 4).padding(.bottom, 28)
            .frame(maxWidth: .infinity)
        }
    }

    private func header(_ s: CoreState) -> some View {
        VStack(spacing: 4) {
            Text(Words.stateWord(s))
                .font(.system(size: 44, weight: .bold, design: .rounded))
                .foregroundStyle(Palette.text)
                .contentTransition(.numericText())
                .accessibilityAddTraits(.isHeader)
            let line = Words.explain(s)
            if !line.isEmpty { Text(line).font(.title3).foregroundStyle(Palette.text2).multilineTextAlignment(.center) }
            TimelineView(.periodic(from: .now, by: 1)) { ctx in
                let now = Int64(ctx.date.timeIntervalSince1970 * 1000)
                if s.link.phase == .reconnecting {
                    let left = s.link.nextTryAt.map { max(0, ($0 - now) / 1000) }
                    Text(left.map { $0 > 0 ? "Попытка через \($0) с" : "Пробую снова…" } ?? "Ищу прокси…")
                        .font(.callout.monospacedDigit()).foregroundStyle(Palette.warn)
                } else if s.onSince > 0 {
                    Text("Без перерыва \(Words.uptime(now - s.onSince))").font(.callout).foregroundStyle(Palette.text2)
                } else {
                    Text(" ").font(.callout)
                }
            }
        }
        .frame(maxWidth: .infinity)
    }

    private func controls(_ s: CoreState) -> some View {
        let trouble = [.reconnecting, .offline, .blocked].contains(s.link.phase)
        return GlassEffectContainer(spacing: 10) {
            HStack(spacing: 10) {
                ProxyMenu(store: store, state: s)
                    .glassEffectID("pick", in: glassSpace)
                if trouble {
                    Button { store.send("retry_link") } label: { Label("Проверить снова", systemImage: "arrow.clockwise") }
                        .prominent().glassEffectID("retry", in: glassSpace)
                } else {
                    Button { store.runChecks() } label: {
                        Label(store.checking ? "Проверяю…" : "Проверить", systemImage: "stethoscope")
                    }
                    .quiet().disabled(store.checking).glassEffectID("check", in: glassSpace)
                    Button { store.runSpeed() } label: {
                        Label(store.measuring ? "Измеряю…" : store.speed[s.active ?? ""].map { String(format: "%.0f Мбит/с", $0) } ?? "Измерить скорость", systemImage: "gauge.with.dots.needle.67percent")
                    }
                    .quiet().disabled(store.measuring).glassEffectID("speed", in: glassSpace)
                    .help(store.speed[s.active ?? ""] != nil ? "Последний замер. Нажмите, чтобы измерить снова" : "")
                }
                if !s.guardState.frozen.isEmpty {
                    Button { Task { await store.change("release_frozen") } } label: { Label("Разморозить", systemImage: "snowflake") }
                        .quiet().tint(Palette.frost).glassEffectID("thaw", in: glassSpace)
                        .help("Программы продолжат работу, но ИИ-сервисы останутся закрыты")
                }
                if s.link.onBackup, let home = s.proxies.first(where: { $0.id == s.home }) {
                    Button { Task { await store.change("set_active", ["id": home.id]) } } label: { Label("Вернуть «\(home.name)»", systemImage: "arrow.uturn.backward") }
                        .quiet().glassEffectID("back", in: glassSpace)
                }
            }
            .controlSize(.large)
        }
    }

    @ViewBuilder private func callouts(_ s: CoreState) -> some View {
        ForEach(([s.relayError] + s.applyErrors).filter { !$0.isEmpty }, id: \.self) { e in
            Callout(text: e, symbol: "exclamationmark.octagon.fill", tone: .danger)
        }
        let stale = s.apps.filter { s.stale.contains($0.id) }
        let codex = s.on && s.tools.codexCli.running && !s.tools.codexCli.connected
        if !stale.isEmpty || codex {
            HStack(spacing: 12) {
                Callout(text: "Нужен перезапуск: " + Words.list(stale.map(\.name) + (codex ? ["codex в терминале"] : [])), symbol: "arrow.triangle.2.circlepath", tone: .warn)
                ForEach(stale) { a in Button("Перезапустить \(a.name)") { store.restart(a) }.quiet().buttonBorderShape(.capsule).controlSize(.large) }
            }
        }
    }

    private func latencyCard(_ s: CoreState) -> some View {
        let points = store.latency
        let last = points.last?.ms
        return VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                SectionTitle("Задержка")
                Spacer()
                if let last, s.link.phase == .online {
                    Text("\(last) мс").font(.system(size: 22, weight: .semibold, design: .rounded).monospacedDigit()).foregroundStyle(Palette.accent)
                }
            }
            if s.link.phase == .off || points.allSatisfy({ $0.ms == nil }) {
                Text(s.link.phase == .off ? "Появится после включения" : "Замеров пока нет")
                    .foregroundStyle(Palette.text2).frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                Chart {
                    ForEach(Array(points.enumerated()), id: \.offset) { _, p in
                        if let ms = p.ms {
                            let x = Date(timeIntervalSince1970: Double(p.ts) / 1000)
                            AreaMark(x: .value("Время", x), y: .value("мс", ms))
                                .foregroundStyle(LinearGradient(colors: [Palette.accent.opacity(0.35), Palette.accent.opacity(0.02)], startPoint: .top, endPoint: .bottom))
                                .interpolationMethod(.monotone)
                            LineMark(x: .value("Время", x), y: .value("мс", ms))
                                .foregroundStyle(Palette.accent).interpolationMethod(.monotone)
                        }
                    }
                }
                .chartXAxis(.hidden)
                .chartYAxis { AxisMarks(position: .leading, values: .automatic(desiredCount: 3)) }
                .accessibilityLabel("Задержка за 10 минут")
                HStack { Text("10 мин"); Spacer(); Text("сейчас") }.font(.caption2).foregroundStyle(Palette.text2)
            }
        }
        .frame(height: 140)
        .card()
    }

    private func guardCard(_ s: CoreState) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                SectionTitle("Защита от утечки")
                Spacer()
                Button("Журнал") { store.sheet = .eventLog }.buttonStyle(.link).tint(Palette.accent)
                Toggle("Защита от утечки", isOn: store.option("protect") { $0.guardState.protect })
                    .labelsHidden().toggleStyle(.switch).tint(Palette.accent)
            }
            if !s.guardState.protect {
                Text("Защита выключена: при обрыве программы не замирают, а в закрытой стране ИИ-сервисы открыты")
                    .font(.callout).foregroundStyle(Palette.warn)
            }
            if store.events.isEmpty {
                Text("Обрывов не было").foregroundStyle(Palette.text2)
            }
            ForEach(Array(store.events.prefix(s.guardState.protect ? 3 : 2).enumerated()), id: \.offset) { _, e in EventRow(event: e) }
            Spacer(minLength: 0)
        }
        .frame(maxWidth: .infinity, minHeight: 140, maxHeight: .infinity, alignment: .topLeading)
        .card()
    }
}

struct Callout: View {
    var text: String
    var symbol: String
    var tone: Tone
    var body: some View {
        Label { Text(text).foregroundStyle(Palette.text) } icon: { Image(systemName: symbol).foregroundStyle(tone.color) }
            .frame(maxWidth: .infinity, alignment: .leading)
            .card(14, tint: tone.color)
    }
}

struct EventRow: View {
    var event: LinkEvent
    var body: some View {
        let (symbol, tone): (String, Tone) = switch event.kind {
        case "lost", "blocked": ("bolt.horizontal.circle", .warn)
        case "back", "returned": ("checkmark.circle", .good)
        case "frozen": ("snowflake", .frost)
        case "thawed": ("sun.max", .good)
        case "switched": ("arrow.left.arrow.right.circle", .busy)
        default: ("wifi", .idle)
        }
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: symbol).foregroundStyle(tone.color).frame(width: 16)
            VStack(alignment: .leading, spacing: 1) {
                Text(event.text).font(.callout).foregroundStyle(Palette.text)
                Text(Words.when(event.ts)).font(.caption).foregroundStyle(Palette.text2)
            }
        }
    }
}

struct ChecksCard: View {
    var items: [CheckItem]
    var close: () -> Void
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                SectionTitle("Проверка прокси")
                Spacer()
                Button("Закрыть", systemImage: "xmark", action: close).labelStyle(.iconOnly).buttonStyle(.plain).foregroundStyle(Palette.text2)
            }
            CheckList(items: items)
        }
        .card()
    }
}

struct CheckList: View {
    var items: [CheckItem]
    var body: some View {
        VStack(spacing: 7) {
            ForEach(items) { c in
                HStack(alignment: .firstTextBaseline) {
                    Image(systemName: c.status == "ok" ? "checkmark.circle.fill" : c.status == "fail" ? "xmark.circle.fill" : c.status == "warn" ? "exclamationmark.triangle.fill" : "questionmark.circle")
                        .foregroundStyle(c.status == "ok" ? Palette.good : c.status == "fail" ? Palette.danger : c.status == "warn" ? Palette.warn : Palette.text2)
                    Text(c.name).fontWeight(.medium)
                    Text(c.text).foregroundStyle(Palette.text2)
                    Spacer()
                    if let ms = c.ms { Text("\(ms) мс").font(.callout.monospacedDigit()).foregroundStyle(Palette.text2) }
                }
            }
        }
    }
}

struct ProxyMenu: View {
    var store: Store
    var state: CoreState
    var body: some View {
        Menu {
            ForEach(state.proxies) { p in
                Button {
                    Task { await store.change("set_active", ["id": p.id]) }
                } label: {
                    if p.active { Label(p.name, systemImage: "checkmark") } else { Text(p.name) }
                }
            }
            Divider()
            Button("Добавить прокси", systemImage: "plus") { store.sheet = .addProxy; store.openMain() }
        } label: {
            Label(state.proxies.first { $0.active }?.name ?? "Выбрать прокси", systemImage: "point.3.connected.trianglepath.dotted")
        }
        .menuStyle(.button).quiet().fixedSize()
        .accessibilityLabel("Выбрать прокси")
    }
}

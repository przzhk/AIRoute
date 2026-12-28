import SwiftUI

/// Three steps: proxy, apps, power on.
struct SetupView: View {
    var store: Store
    @State private var step = 0
    @State private var adding = false
    @Namespace private var space
    private let steps = ["Прокси", "Программы", "Включение"]

    var body: some View {
        let s = store.state
        ZStack {
            TideBackground(tone: s.map(Words.tone) ?? .idle).ignoresSafeArea()
            VStack(spacing: 22) {
                GlassEffectContainer(spacing: 4) {
                    HStack(spacing: 4) {
                        ForEach(Array(steps.enumerated()), id: \.offset) { i, name in
                            Button { if i < step { go(i) } } label: {
                                HStack(spacing: 6) {
                                    Image(systemName: i < step ? "checkmark.circle.fill" : "\(i + 1).circle")
                                    Text(name)
                                }
                                .fontWeight(i == step ? .semibold : .regular)
                                .foregroundStyle(i == step ? Palette.text : Palette.text2)
                                .padding(.horizontal, 14).padding(.vertical, 8)
                            }
                            .buttonStyle(.plain)
                            .tideGlass(Capsule(), tint: i == step ? Palette.accent.opacity(0.3) : nil, interactive: true)
                            .glassEffectID(i, in: space)
                        }
                    }
                }
                .padding(.top, 18)
                ScrollView {
                    VStack(spacing: 16) {
                        if let s {
                            switch step {
                            case 0: proxy(s)
                            case 1: apps(s)
                            default: power(s)
                            }
                        }
                    }
                    .frame(maxWidth: 520).padding(.horizontal, 24).frame(maxWidth: .infinity)
                    .transition(Motion.reduced ? .opacity : .asymmetric(insertion: .move(edge: .trailing).combined(with: .opacity), removal: .opacity))
                    .id(step)
                }
                Button(s?.setupDone == true ? "Закрыть настройку" : "Пропустить настройку") { finish() }
                    .buttonStyle(.link).padding(.bottom, 16)
            }
        }
    }

    private func go(_ i: Int) { withAnimation(Motion.spring) { step = i } }

    private func finish() {
        store.set("setupDone", true)
        withAnimation(Motion.spring) { store.setupShown = false }
    }

    private func heading(_ title: String, _ sub: String = "") -> some View {
        VStack(spacing: 6) {
            Text(title).font(.system(size: 30, weight: .bold, design: .rounded)).multilineTextAlignment(.center)
            if !sub.isEmpty { Text(sub).foregroundStyle(Palette.text2).multilineTextAlignment(.center) }
        }
    }

    @ViewBuilder private func proxy(_ s: CoreState) -> some View {
        if s.proxies.isEmpty || adding {
            heading("Вставьте строку прокси", "Она в письме или личном кабинете сервиса, где вы взяли прокси")
            AddProxyForm(store: store, done: { adding = false; if !(store.state?.proxies.isEmpty ?? true) { go(1) } }).card()
        } else {
            heading("Через какой прокси идти")
            VStack(spacing: 10) {
                ForEach(s.proxies) { p in
                    Button { Task { await store.change("set_active", ["id": p.id]) } } label: {
                        HStack {
                            Image(systemName: p.active ? "largecircle.fill.circle" : "circle").foregroundStyle(Palette.accent)
                            Text(p.name).fontWeight(.semibold)
                            Text(p.display).font(.caption.monospaced()).foregroundStyle(Palette.text2).lineLimit(1)
                            Spacer()
                        }.contentShape(Rectangle())
                    }.buttonStyle(.plain)
                }
            }.card()
            if let checks = store.checks { CheckList(items: checks).card() }
            HStack {
                Button("Добавить другой") { adding = true }.quiet()
                Button("Продолжить без проверки") { go(1) }.quiet()
                Button(store.checking ? "Проверяю…" : "Проверить и продолжить") {
                    store.checking = true
                    Task {
                        let r: [CheckItem]? = await store.request("run_checks")
                        store.checks = r; store.checking = false
                        if let r, !r.contains(where: { $0.status == "fail" }) { go(1) }
                    }
                }.prominent().disabled(store.checking)
            }.controlSize(.large)
        }
    }

    @ViewBuilder private func apps(_ s: CoreState) -> some View {
        heading("Что пустить через прокси")
        VStack(spacing: 12) {
            ForEach(s.groups.filter { $0.id != "other" } + s.presets.filter { $0.id == "cursor" }) { g in
                let program = g.id == "openai" ? "chatgpt" : g.id
                let group = s.groups.contains(g)
                let on = (group ? s.groupsOn[g.id] : s.presetsOn[g.id]) ?? false
                HStack(spacing: 12) {
                    AppMark(id: g.id, icon: store.icons[g.id == "openai" ? "chatgpt" : g.id], size: 30)
                    VStack(alignment: .leading) {
                        Text(g.name).fontWeight(.semibold)
                        if store.installed[program] == false { Text("Не установлен").font(.caption).foregroundStyle(Palette.text2) }
                    }
                    Spacer()
                    if store.installed[program] == false {
                        if case .running(let p)? = store.installs[program] { Text(Words.stage(p)).font(.caption).foregroundStyle(Palette.text2) }
                        else { Button("Установить") { store.install(program) }.disabled(!(s.on && s.link.phase == .online)).help("Чтобы установить, включите AIRoute") }
                    }
                    Toggle(g.name, isOn: Binding(get: { on }, set: { store.set("\(group ? "group" : "preset"):\(g.id)", $0) }))
                        .labelsHidden().toggleStyle(.switch).tint(Palette.accent)
                }
            }
        }.card()
        let any = s.groupsOn.values.contains(true) || s.presetsOn.values.contains(true)
        if !any { Text("Отметьте хотя бы одну программу").foregroundStyle(Palette.warn) }
        HStack {
            Button("Назад") { go(0) }.quiet()
            Button("Продолжить") { go(2) }.prominent().disabled(!any)
        }.controlSize(.large)
    }

    @ViewBuilder private func power(_ s: CoreState) -> some View {
        heading(s.link.phase == .off ? "Осталось включить" : s.link.phase == .online ? "Всё работает" : Words.stateWord(s),
                s.on ? Words.explain(s) : "Выключить можно в любой момент: прежние настройки macOS вернутся")
        Button { store.togglePower() } label: {
            Image(systemName: "power").font(.system(size: 56, weight: .medium))
                .foregroundStyle(s.on ? Words.tone(s).color : Palette.text)
                .frame(width: 170, height: 170).contentShape(Circle())
        }
        .buttonStyle(.plain)
        .tideGlass(Circle(), tint: s.on ? Words.tone(s).color.opacity(0.25) : nil, interactive: true)
        .accessibilityLabel(s.on ? "Выключить AIRoute" : "Включить AIRoute")
        .padding(8)
        let stale = s.apps.filter { s.stale.contains($0.id) }
        if !stale.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                SectionTitle("Перезапустите открытые программы")
                Text("Через прокси они пойдут только после этого. Сначала сохраните в них работу").foregroundStyle(Palette.text2)
                ForEach(stale) { a in HStack { Text(a.name); Spacer(); Button("Перезапустить") { store.restart(a) } } }
            }.card()
        }
        HStack {
            Button("Назад") { go(1) }.quiet()
            if [.reconnecting, .blocked].contains(s.link.phase) { Button("Изменить прокси") { go(0) }.quiet() }
            Button(s.on ? "Открыть AIRoute" : "Закончить без включения") { finish() }.prominent()
        }.controlSize(.large)
    }
}

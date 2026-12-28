import SwiftUI

/// Menu bar popover: replaces the Windows tray menu.
struct MenuBarPanel: View {
    var store: Store
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let fatal = store.fatal {
                Text(fatal).foregroundStyle(Palette.danger).fixedSize(horizontal: false, vertical: true)
                FatalActions(store: store)
            } else if let s = store.state {
                let tone = Words.tone(s)
                HStack(spacing: 12) {
                    Button { store.togglePower() } label: {
                        Image(systemName: "power").font(.title2.weight(.semibold))
                            .foregroundStyle(s.on ? tone.color : Palette.text)
                            .frame(width: 48, height: 48).contentShape(Circle())
                    }
                    .buttonStyle(.plain)
                    .tideGlass(Circle(), tint: s.on ? tone.color.opacity(0.25) : nil, interactive: true)
                    .accessibilityLabel(s.on ? "Выключить AIRoute" : "Включить AIRoute")
                    VStack(alignment: .leading, spacing: 2) {
                        Text(Words.stateWord(s)).font(.system(.title3, design: .rounded).weight(.bold))
                        Text(s.link.phase == .online && !s.link.onBackup ? "\(Words.flag(s.country)) \(Words.country(s.country))" : Words.explain(s))
                            .font(.caption).foregroundStyle(Palette.text2).lineLimit(3)
                    }
                    Spacer()
                }
                if !s.proxies.isEmpty {
                    VStack(spacing: 2) {
                        ForEach(s.proxies) { p in
                            Button { Task { await store.change("set_active", ["id": p.id]) } } label: {
                                HStack {
                                    Image(systemName: "checkmark").opacity(p.active ? 1 : 0).foregroundStyle(Palette.accent)
                                    Text(p.name)
                                    Spacer()
                                    if p.active, s.link.phase == .online, let ms = store.latency.last?.ms { Text("\(ms) мс").monospacedDigit().foregroundStyle(Palette.text2) }
                                }.padding(.vertical, 4).padding(.horizontal, 6).contentShape(Rectangle())
                            }.buttonStyle(.plain)
                        }
                    }.card(6)
                }
                Toggle("Прокси для программ", isOn: store.power).toggleStyle(.switch).tint(Palette.accent)
                GlassEffectContainer(spacing: 8) {
                    HStack(spacing: 8) {
                        if !s.guardState.frozen.isEmpty {
                            Button("Разморозить") { Task { await store.change("release_frozen") } }.prominent()
                        }
                        Button(store.checking ? "Проверяю…" : "Проверить прокси") { store.runChecks() }.quiet().disabled(store.checking)
                        Button("Мини-окно") { openWindow(id: "mini") }.quiet()
                    }
                }
                if let checks = store.checks { CheckList(items: checks).font(.caption) }
            }
            Divider()
            HStack {
                Button("Открыть AIRoute") { openMainWindow(openWindow) }
                Spacer()
                Button("Выйти") { store.quit() }.keyboardShortcut("q")
            }.buttonStyle(.plain)
        }
        .padding(14)
        .frame(width: 320)
    }
}

/// Small always-on-top window.
struct MiniView: View {
    var store: Store
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        ZStack {
            TideBackground(tone: store.state.map(Words.tone) ?? .idle).ignoresSafeArea()
            if let s = store.state {
                if s.proxies.isEmpty {
                    VStack(spacing: 10) {
                        Text("Прокси пока нет")
                        Button("Добавить прокси") { openMainWindow(openWindow); store.sheet = .addProxy }.prominent()
                    }
                } else {
                    content(s)
                }
            }
        }
        .frame(width: 340, height: 200)
    }

    private func content(_ s: CoreState) -> some View {
        let tone = Words.tone(s)
        let trouble = [.reconnecting, .offline, .blocked].contains(s.link.phase)
        return VStack(spacing: 12) {
            HStack(spacing: 14) {
                Button { store.togglePower() } label: {
                    Image(systemName: s.guardState.frozen.isEmpty ? "power" : "snowflake").font(.system(size: 26, weight: .medium))
                        .foregroundStyle(s.on ? tone.color : Palette.text)
                        .frame(width: 68, height: 68).contentShape(Circle())
                }
                .buttonStyle(.plain)
                .tideGlass(Circle(), tint: s.on ? tone.color.opacity(0.22) : nil, interactive: true)
                .accessibilityLabel(s.on ? "Выключить AIRoute" : "Включить AIRoute")
                VStack(alignment: .leading, spacing: 2) {
                    Text(Words.stateWord(s)).font(.system(.title2, design: .rounded).weight(.bold))
                    Text(s.on ? "\(Words.flag(s.country)) \(Words.country(s.country))" : "Напрямую").foregroundStyle(Palette.text2)
                    if s.link.phase == .online, let ms = store.latency.last?.ms {
                        Text("\(ms) мс").font(.callout.monospacedDigit()).foregroundStyle(tone.color)
                    } else if trouble {
                        Text("ищу прокси…").font(.callout).foregroundStyle(tone.color)
                    }
                }
                Spacer()
            }
            GlassEffectContainer(spacing: 8) {
                HStack(spacing: 8) {
                    ProxyMenu(store: store, state: s)
                    Spacer()
                    if trouble { Button("Проверить") { store.send("retry_link") }.prominent() }
                    Button { openMainWindow(openWindow) } label: { Image(systemName: "macwindow") }
                        .quiet().help("Открыть AIRoute").accessibilityLabel("Открыть AIRoute")
                }
            }
        }
        .padding(.horizontal, 18).padding(.bottom, 8)
    }
}

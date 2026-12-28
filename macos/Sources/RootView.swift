import SwiftUI

struct RootView: View {
    var store: Store
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        @Bindable var store = store
        // the wizard replaces the main view rather than covering it: glass underneath would still show through
        SwiftUI.Group {
            if store.setupShown {
                SetupView(store: store).transition(.opacity)
            } else {
                NavigationSplitView {
                    sidebar
                } detail: {
                    ZStack {
                        TideBackground(tone: store.state.map(Words.tone) ?? .idle)
                            .backgroundExtensionEffect()
                            .ignoresSafeArea()
                        detail
                    }
                    .overlay(alignment: .bottom) { ToastStack(store: store) }
                }
                .navigationSplitViewStyle(.balanced)
                .transition(.opacity)
            }
        }
        .foregroundStyle(Palette.text)
        .tint(Palette.accent)
        .sheet(item: $store.sheet) { SheetHost(store: store, kind: $0) }
        .onAppear { store.openMain = { openMainWindow(openWindow) } }
        .frame(minWidth: 900, minHeight: 620)
    }

    private var sidebar: some View {
        List(selection: Binding(get: { store.screen }, set: { if let v = $0 { withAnimation(Motion.spring) { store.screen = v } } })) {
            ForEach(Screen.allCases) { s in
                Label { Text(s.title) } icon: { Image(systemName: s.symbol).foregroundStyle(Palette.accent) }.tag(s).font(.body.weight(.medium)).padding(.vertical, 3)
            }
        }
        .tint(Palette.accent)
        .navigationSplitViewColumnWidth(min: 190, ideal: 210, max: 250)
        .safeAreaInset(edge: .bottom) {
            if let s = store.state {
                let tone = Words.tone(s)
                HStack(spacing: 10) {
                    Circle().fill(tone.color).frame(width: 10, height: 10)
                        .shadow(color: tone.color.opacity(0.8), radius: 5)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(Words.stateWord(s)).font(.callout.weight(.semibold))
                        Text(s.proxies.first { $0.active }?.name ?? "Прокси пока нет").font(.caption).foregroundStyle(Palette.text2).lineLimit(1)
                    }
                    Spacer()
                    Toggle("Прокси для программ", isOn: store.power).labelsHidden().toggleStyle(.switch).controlSize(.mini).tint(Palette.accent)
                }
                .padding(12)
                .background(Palette.surface.opacity(0.55), in: RoundedRectangle(cornerRadius: 14))
                .padding(10)
                .accessibilityElement(children: .combine)
            }
        }
    }

    @ViewBuilder private var detail: some View {
        if let fatal = store.fatal {
            VStack(spacing: 14) {
                Image(systemName: "exclamationmark.octagon").font(.system(size: 46)).foregroundStyle(Palette.danger)
                Text(fatal).multilineTextAlignment(.center).frame(maxWidth: 420)
                FatalActions(store: store)
                Button("Выйти") { store.quit() }.quiet()
            }.card(28)
        } else if store.state == nil {
            ProgressView("Запускаю AIRoute…")
        } else {
            SwiftUI.Group {
                switch store.screen {
                case .home: HomeView(store: store)
                case .proxies: ProxiesView(store: store)
                case .apps: AppsView(store: store)
                case .settings: SettingsView(store: store)
                }
            }
            .transition(.opacity)
        }
    }
}

/// What can be done when the backend is gone.
struct FatalActions: View {
    var store: Store
    var body: some View {
        if store.canRelease {
            Button("Запустить снова") { store.retryBackend() }.prominent()
            Button("Вернуть настройки macOS") { store.releaseSettings() }.quiet()
            Text("После этого ИИ-сервисы будут подключаться напрямую").font(.caption).foregroundStyle(Palette.text2)
        }
    }
}

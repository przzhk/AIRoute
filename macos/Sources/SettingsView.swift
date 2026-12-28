import SwiftUI

struct SettingsView: View {
    var store: Store
    @State private var withPasswords = false

    var body: some View {
        if let s = store.state {
            Page(title: "Настройки") { EmptyView() } content: {
                section("Вид и запуск") {
                    row("Тема") {
                        Picker("Тема", selection: Binding(get: { s.theme }, set: { store.set("theme", $0) })) {
                            Text("Как в macOS").tag("system"); Text("Светлая").tag("light"); Text("Тёмная").tag("dark")
                        }.pickerStyle(.segmented).labelsHidden().fixedSize()
                    }
                    row("Запускать при входе в macOS") {
                        toggle("Запускать при входе в macOS", Binding(get: { s.autostart }, set: { store.setAutostart($0) }))
                    }
                    row("Уведомления", "Когда прокси пропал, вернулся или сменилась страна") {
                        toggle("Уведомления", store.option("notify") { $0.notify })
                    }
                    row("Быстрая настройка") { Button("Пройти заново") { store.setupShown = true } }
                }
                section("Защита и проверки") {
                    row("Проверять прокси", "Связь и страну выхода. После сна и смены сети проверка идёт всегда") {
                        Picker("Как часто проверять прокси", selection: Binding(get: { s.autoCheckMin }, set: { store.set("autoCheckMin", $0) })) {
                            ForEach(Array(Set([0, 1, 3, 5, 10, 30, 60, s.autoCheckMin])).sorted(), id: \.self) { Text(Words.every($0)).tag($0) }
                        }.labelsHidden().fixedSize()
                    }
                    row("Защита от утечки", "Пока прокси не отвечает или вышел в закрытой стране, ИИ-сервисы не выходят в сеть с вашего адреса") {
                        toggle("Защита от утечки", store.option("protect") { $0.guardState.protect })
                    }
                    row("Замораживать программы", s.guardState.protect
                        ? "При обрыве Claude, ChatGPT, Antigravity, Grok Build, Claude Code и Codex CLI замирают, а потом продолжают с того же места. Браузеры не трогаем"
                        : "Работает вместе с защитой") {
                        toggle("Замораживать программы", store.option("freeze") { $0.guardState.freeze }).disabled(!s.guardState.protect)
                    }
                }
                section("Файл настроек") {
                    row("Файл настроек") {
                        Button("Загрузить") { store.importSettings() }
                        Button("Сохранить") { store.exportSettings(withPasswords: withPasswords) }
                    }
                    row("Сохранять с паролями", "В файле они будут открытым текстом", warn: true) { toggle("Сохранять с паролями", $withPasswords) }
                }
                section("Обслуживание") {
                    row("Диагностика") {
                        Button("Журнал") { store.send("open_log") }
                        Button("Папка") { store.send("open_dir") }
                    }
                    row("Локальный адрес") {
                        Text("127.0.0.1:\(String(s.relayPort))").monospaced().textSelection(.enabled)
                        CopyButton(text: "127.0.0.1:\(s.relayPort)", label: "Копировать")
                    }
                    row("Вернуть настройки macOS как были", "Прокси отключится у всех программ") {
                        Button("Выключить всё", role: .destructive) {
                            if store.confirm("Выключить прокси для всех программ и вернуть прежние настройки macOS?", "Выключить всё") {
                                Task { await store.change("turn_off") }
                            }
                        }.tint(Palette.danger)
                    }
                }
                Text("AIRoute \(s.version)").font(.caption).foregroundStyle(Palette.text2).frame(maxWidth: .infinity)
            }
        }
    }

    private func section(_ title: String, @ViewBuilder _ content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionTitle(title).padding(.leading, 4)
            VStack(spacing: 0) { content() }.card(6)
        }
    }

    private func row(_ title: String, _ info: String? = nil, warn: Bool = false, @ViewBuilder _ trailing: () -> some View) -> some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                if let info { Text(info).font(.caption).foregroundStyle(warn ? Palette.warn : Palette.text2).fixedSize(horizontal: false, vertical: true) }
            }
            Spacer(minLength: 16)
            trailing()
        }
        .padding(.horizontal, 12).padding(.vertical, 9)
    }

    private func toggle(_ label: String, _ on: Binding<Bool>) -> some View {
        Toggle(label, isOn: on).labelsHidden().toggleStyle(.switch).tint(Palette.accent)
    }
}

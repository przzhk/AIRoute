import SwiftUI
import UniformTypeIdentifiers

struct ServerFlowView: View {
    var store: Store
    var done: () -> Void
    private var flow: ServerFlow { store.server }

    var body: some View {
        @Bindable var f = store.server
        VStack(alignment: .leading, spacing: 12) {
            if let e = flow.error {
                Label(e, systemImage: "exclamationmark.triangle.fill").foregroundStyle(Palette.danger).fixedSize(horizontal: false, vertical: true)
            }
            switch flow.step {
            case .login:
                hint(flow.removing == nil ? "Подойдёт свежий сервер с Debian или Ubuntu. Адрес, имя и пароль есть в письме хостинга"
                     : "Программа войдёт на сервер и удалит свой прокси. Остальное на сервере не тронет")
                TextField("Адрес сервера (203.0.113.5)", text: $f.host)
                TextField("Имя пользователя", text: $f.user)
                if f.keyPath.isEmpty {
                    SecureField("Пароль", text: $f.password)
                } else {
                    HStack {
                        Label("Файл ключа: \((f.keyPath as NSString).lastPathComponent)", systemImage: "key")
                        Spacer()
                        Button("Войти по паролю") { f.keyPath = "" }
                    }
                }
                hint(f.keyPath.isEmpty ? "Пароль программа не сохраняет" : "Файл ключа программа не копирует")
                DisclosureGroup("Порт и вход по ключу") {
                    HStack {
                        TextField("Порт SSH", text: $f.port).frame(width: 90)
                        Button(f.keyPath.isEmpty ? "Выбрать файл ключа" : "Выбрать другой файл") { chooseKey() }
                        Spacer()
                    }.padding(.top, 6)
                }
                buttons {
                    if let removing = flow.removing {
                        Button("Только из списка") {
                            if store.confirm("Убрать прокси только из списка? На сервере они останутся работать", "Убрать") {
                                Task { await store.change("server_forget", ["id": removing.id], done: "Прокси убраны из списка"); flow.reset(); done() }
                            }
                        }.quiet()
                    }
                    primary(flow.removing == nil ? "Проверить сервер" : "Убрать с сервера", disabled: !flow.canSubmit, onReturn: flow.removing == nil) {
                        if flow.removing != nil && !store.confirm("Убрать прокси AIRoute с сервера? Если им пользуется другой ваш компьютер, он останется без прокси", "Убрать с сервера") { return }
                        Task { await flow.connect(store) }
                    }
                }
            case .busy(let work):
                if work == .install { hint("Это займёт пару минут. Можно заняться другим: работа продолжится") }
                steps(work)
                buttons {
                    Button(flow.cancelling ? "Отменяем" : "Отменить") { flow.cancel(store, undo: false) }.quiet().disabled(flow.cancelling)
                }
            case .plan(let plan):
                VStack(alignment: .leading, spacing: 8) {
                    pair("Сервер", "\(flow.host), \(plan.country.isEmpty ? "страну узнать не удалось" : Words.country(plan.country))")
                    pair("Система", plan.system)
                    pair("Поставим", plan.installed ? "Ничего нового: прокси AIRoute уже стоит, его ключи и порт сохранятся" : "Прокси VLESS Reality и запасной Hysteria2")
                    pair("Порт", "\(plan.port), TCP и UDP")
                }.card(14)
                ForEach(plan.notes, id: \.self) { Label($0, systemImage: "info.circle").foregroundStyle(Palette.warn).fixedSize(horizontal: false, vertical: true) }
                hint("Отпечаток сервера \(plan.fingerprint)")
                buttons {
                    back
                    primary(plan.installed ? "Проверить и добавить" : "Установить прокси") { Task { await flow.install(store, plan) } }
                }
            case .newPassword:
                hint("Хостинг требует сменить пароль при первом входе. Программа сменит его на сервере")
                HStack {
                    TextField("Новый пароль", text: $f.fresh)
                    Button("Придумать") { f.fresh = String((0..<20).map { _ in "abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789".randomElement()! }) }
                    if !f.fresh.isEmpty { CopyButton(text: f.fresh, label: "Скопировать пароль") }
                }
                hint("Не меньше 8 знаков. Запишите его: программа пароль не сохраняет")
                buttons { back; primary("Сменить пароль", disabled: f.fresh.count < 8) { Task { await flow.newPassword(store) } } }
            case .keyLocked:
                SecureField("Пароль от ключа", text: $f.passphrase)
                buttons { back; primary("Войти", disabled: f.passphrase.isEmpty) { Task { await flow.connect(store) } } }
            case .keyChanged(let print):
                Text("Так бывает после переустановки системы, но так же выглядит подмена. Пароль на сервер не отправлен. Продолжайте, только если переустанавливали сервер")
                    .fixedSize(horizontal: false, vertical: true)
                hint("Новый отпечаток \(print)")
                buttons {
                    Button("Я переустанавливал сервер") { Task { await flow.connect(store, trust: print) } }.quiet()
                    primary("Не продолжать") { flow.reset(); done() }
                }
            case .portClosed(let port):
                Text("Прокси установлен, но связаться с ним не получается. Откройте порт в панели хостинга и проверьте ещё раз").fixedSize(horizontal: false, vertical: true)
                VStack(alignment: .leading, spacing: 8) { pair("Сервер", flow.host); pair("Открыть", "\(port), TCP и UDP") }.card(14)
                buttons {
                    Button("Убрать с сервера") { flow.cancel(store, undo: true); flow.reset(); done() }.quiet()
                    primary("Проверить снова") { Task { await flow.check(store, port: port) } }
                }
            case .slowed:
                Text("Она обрывается после первых килобайт. Обычно так бывает, когда провайдер замедляет этот хостинг: поможет сервер у другого").fixedSize(horizontal: false, vertical: true)
                buttons {
                    Button("Убрать с сервера") { flow.cancel(store, undo: true); flow.reset(); done() }.quiet()
                    primary("Закрыть") { flow.close(store); done() }
                }
            case .done(let text):
                Label(text, systemImage: "checkmark.circle.fill").font(.title3).foregroundStyle(Palette.good)
                buttons { primary("Готово") { flow.close(store); done() } }
            }
        }
        .textFieldStyle(.roundedBorder)
        .controlSize(.large)
    }

    private var back: some View {
        Button("Назад") { withAnimation(Motion.spring) { flow.step = .login; flow.error = nil } }.quiet()
    }
    private func primary(_ title: String, disabled: Bool = false, onReturn: Bool = true, _ action: @escaping () -> Void) -> some View {
        Button(title, action: action).prominent().disabled(disabled).keyboardShortcut(onReturn ? KeyboardShortcut.defaultAction : nil)
    }
    private func buttons(@ViewBuilder _ content: () -> some View) -> some View {
        HStack { Spacer(); content() }.padding(.top, 4)
    }
    private func hint(_ text: String) -> some View {
        Text(text).font(.callout).foregroundStyle(Palette.text2).fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
    }
    private func pair(_ k: String, _ v: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(k).foregroundStyle(Palette.text2).frame(width: 90, alignment: .leading)
            Text(v).fixedSize(horizontal: false, vertical: true)
            Spacer()
        }
    }

    private func steps(_ work: ServerFlow.Work) -> some View {
        let list: [(String, String)] = switch work {
        case .connect: [("connect", "Подключаемся"), ("inspect", "Осматриваем сервер")]
        case .install: [("download", "Скачиваем прокси"), ("install", "Устанавливаем"), ("check", "Проверяем связь")]
        case .check: [("check", "Проверяем связь")]
        case .remove: [("connect", "Подключаемся"), ("remove", "Удаляем прокси")]
        }
        let current = list.firstIndex { $0.0 == flow.progress?.step } ?? 0
        return VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(list.enumerated()), id: \.offset) { i, step in
                HStack(spacing: 10) {
                    if i < current { Image(systemName: "checkmark.circle.fill").foregroundStyle(Palette.good) }
                    else if i == current { ProgressView().controlSize(.small) }
                    else { Image(systemName: "circle").foregroundStyle(Palette.text2) }
                    Text(step.1).foregroundStyle(i <= current ? Palette.text : Palette.text2)
                    if i == current, let p = flow.progress?.percent { Text("\(p) %").monospacedDigit().foregroundStyle(Palette.text2) }
                }
            }
        }.frame(maxWidth: .infinity, alignment: .leading).card(14)
    }

    private func chooseKey() {
        let panel = NSOpenPanel()
        panel.showsHiddenFiles = true
        panel.directoryURL = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".ssh")
        if panel.runModal() == .OK, let url = panel.url { flow.keyPath = url.path }
    }
}

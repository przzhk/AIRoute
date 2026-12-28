import SwiftUI

struct SheetFrame<Content: View>: View {
    var title: String
    var width: CGFloat = 520
    var close: () -> Void
    @ViewBuilder var content: () -> Content
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text(title).font(.system(.title2, design: .rounded).weight(.bold)).accessibilityAddTraits(.isHeader)
                Spacer()
                Button(action: close) { Image(systemName: "xmark") }
                    .quiet().buttonBorderShape(.circle)
                    .keyboardShortcut(.cancelAction).accessibilityLabel("Закрыть")
            }
            content()
        }
        .padding(22)
        .frame(width: width)
    }
}

struct SheetHost: View {
    var store: Store
    var kind: SheetKind
    var close: () -> Void { { store.sheet = nil } }

    var body: some View {
        switch kind {
        case .addProxy: SheetFrame(title: "Новый прокси", close: close) { AddProxyForm(store: store, done: close) }
        case .server: SheetFrame(title: serverTitle, close: { store.server.close(store); store.sheet = nil }) { ServerFlowView(store: store, done: close) }
        case .reputation: SheetFrame(title: "Репутация адреса", width: 560, close: close) { ReputationView(store: store) }
        case .ownDomains: SheetFrame(title: "Свои адреса", close: close) { OwnDomains(store: store, done: close) }
        case .traffic: SheetFrame(title: "Трафик с запуска", width: 600, close: close) { TrafficView(store: store) }
        case .envVars: SheetFrame(title: "Переменные HTTP_PROXY", close: close) { EnvVarsView(store: store) }
        case .eventLog:
            SheetFrame(title: "Журнал связи", close: close) {
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        if store.events.isEmpty { Text("Обрывов не было").foregroundStyle(Palette.text2) }
                        ForEach(Array(store.events.enumerated()), id: \.offset) { _, e in EventRow(event: e) }
                    }.frame(maxWidth: .infinity, alignment: .leading)
                }.frame(height: 340)
            }
        }
    }

    private var serverTitle: String {
        switch store.server.step {
        case .login: store.server.removing == nil ? "Настройте свой сервер" : "Убрать прокси с сервера"
        case .busy(.connect): "Смотрим на сервер"
        case .busy(.install): "Настраиваем сервер"
        case .busy(.check): "Проверяем связь"
        case .busy(.remove): "Убираем с сервера"
        case .plan: "Вот что будет сделано"
        case .newPassword: "Придумайте новый пароль"
        case .keyLocked: "Файл ключа защищён паролем"
        case .keyChanged: "Сервер представился по-другому"
        case .portClosed: "Снаружи порт закрыт"
        case .slowed: "Связь с сервером замедлена"
        case .done: "Готово"
        }
    }
}

struct AddProxyForm: View {
    var store: Store
    var submit = "Проверить и добавить"
    var done: () -> Void
    @State private var way = 0
    @State private var line = ""
    @State private var name = ""
    @State private var scheme = "http"
    @State private var host = ""
    @State private var port = ""
    @State private var user = ""
    @State private var password = ""
    @State private var preview: String?
    @State private var problem: String?
    @State private var busy = false

    private var raw: String {
        guard way == 1 else { return line.trimmingCharacters(in: .whitespacesAndNewlines) }
        guard !host.isEmpty, !port.isEmpty else { return "" }
        let q = { (s: String) in s.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? s }
        let auth = user.isEmpty ? "" : "\(q(user)):\(q(password))@"
        return "\(scheme)://\(auth)\(host):\(port)"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Picker("Способ", selection: $way) {
                Text("Строкой").tag(0); Text("По полям").tag(1); Text("Свой сервер").tag(2)
            }.pickerStyle(.segmented).labelsHidden()
            if way == 2 {
                ServerFlowView(store: store, done: done)
            } else {
                if way == 0 {
                    TextField("Строка прокси или ссылка vless://, hysteria2://", text: $line, axis: .vertical)
                        .lineLimit(2...4).textFieldStyle(.roundedBorder).font(.body.monospaced())
                    Text("HTTP, HTTPS, SOCKS5, VLESS или Hysteria2. Строка есть в письме или личном кабинете сервиса, где вы взяли прокси")
                        .font(.caption).foregroundStyle(Palette.text2)
                } else {
                    Picker("Тип прокси", selection: $scheme) {
                        Text("HTTP").tag("http"); Text("HTTPS").tag("https"); Text("SOCKS5").tag("socks5")
                    }.pickerStyle(.segmented)
                    HStack {
                        TextField("Адрес", text: $host)
                        TextField("Порт", text: $port).frame(width: 90)
                    }.textFieldStyle(.roundedBorder)
                    HStack {
                        TextField("Логин, если есть", text: $user)
                        SecureField("Пароль", text: $password)
                    }.textFieldStyle(.roundedBorder)
                }
                if let preview { Label(preview, systemImage: "checkmark.circle").font(.callout.monospaced()).foregroundStyle(Palette.good) }
                if let problem { Label(problem, systemImage: "exclamationmark.triangle").font(.callout).foregroundStyle(Palette.danger) }
                TextField("Название, если нужно (например, Германия)", text: $name).textFieldStyle(.roundedBorder)
                HStack {
                    Spacer()
                    Button("Отмена", action: done).quiet()
                    Button(submit) { add() }.prominent().disabled(preview == nil || busy).keyboardShortcut(.defaultAction)
                }.controlSize(.large)
            }
        }
        .onChange(of: raw) { validate() }
    }

    private func validate() {
        preview = nil; problem = nil
        let value = raw
        guard !value.isEmpty else { return }
        Task {
            struct Shown: Decodable { var display: String }
            do {
                let data = try await store.backend.call("parse_proxy_cmd", ["raw": value])
                let shown = try JSONDecoder().decode(Shown.self, from: data)
                if value == raw { preview = shown.display }
            } catch { if value == raw { problem = error.localizedDescription } }
        }
    }

    private func add() {
        busy = true
        Task {
            if await store.change("add_proxy", ["raw": raw, "name": name], done: "Прокси добавлен") { done() }
            busy = false
        }
    }
}

struct ReputationView: View {
    var store: Store
    @State private var key = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                if let r = store.reputation?.report {
                    HStack {
                        Text(r.ip).font(.title3.monospaced()).textSelection(.enabled)
                        CopyButton(text: r.ip, label: "Скопировать адрес")
                        Spacer()
                        Text("Спрашивали \(Words.when(r.sources.map(\.at).max() ?? 0))").font(.caption).foregroundStyle(Palette.text2)
                    }
                    SectionTitle("Что говорят базы")
                    VStack(spacing: 10) {
                        ForEach(r.sources, id: \.source) { e in
                            let (text, tone) = Words.finding(e)
                            VStack(alignment: .leading, spacing: 2) {
                                HStack {
                                    Image(systemName: tone == .good ? "checkmark.circle.fill" : tone == .idle ? "questionmark.circle" : "exclamationmark.triangle.fill").foregroundStyle(tone.color)
                                    Text(Words.source(e.source)).fontWeight(.medium)
                                    Spacer()
                                }
                                Text(text).font(.callout).foregroundStyle(Palette.text2)
                                if let retry = e.retry { Text("Повторный запрос не прошёл (\(Words.gap(retry))), показан прежний ответ").font(.caption).foregroundStyle(Palette.warn) }
                                if let d = e.listDate { Text("Список Spamhaus DROP от \(Words.when(d)), © The Spamhaus Project").font(.caption).foregroundStyle(Palette.text2) }
                            }
                        }
                    }.card(14)
                    if let ai = r.ai {
                        SectionTitle("Как адрес видят ИИ-сервисы")
                        VStack(spacing: 8) {
                            ForEach(ai.items) { item in
                                let (text, tone) = Words.ai(item)
                                HStack { Text(item.name); Spacer(); Pill(text: text, tone: tone) }
                            }
                        }.card(14)
                        Text("«Отвечает» значит только, что на запрос без входа сервис не отказал по стране.").font(.caption).foregroundStyle(Palette.text2)
                    }
                } else {
                    Text("Адрес прокси получат только эти службы. Хост, логин и пароль прокси не получит никто.")
                    Text("proxycheck.io — чей это адрес\nStopForumSpam — жалобы на спам\nDroneBL и SpamCop — списки блокировок, запрос идёт через dns.google\nAnthropic, OpenAI и Google — пробный запрос без входа в аккаунт")
                        .foregroundStyle(Palette.text2)
                    Text("Список Spamhaus AIRoute скачивает и сверяет на этом компьютере.").foregroundStyle(Palette.text2)
                }
                HStack {
                    Button(store.reputationBusy ? "Проверяю, это занимает до 20 секунд" : store.reputation?.report == nil ? "Проверить" : "Проверить снова") { store.checkReputation() }
                        .prominent().disabled(store.reputationBusy || store.state?.link.phase != .online)
                    if store.state?.link.phase != .online { Text("Адрес выхода неизвестен: нужна связь с прокси").font(.caption).foregroundStyle(Palette.text2) }
                }
                SectionTitle("Свой ключ proxycheck.io")
                Text("Не обязателен. Без ключа служба отвечает на 100 запросов в сутки с одного адреса, с бесплатным ключом на 1000.").font(.caption).foregroundStyle(Palette.text2)
                if let tail = store.reputation?.keyTail, !tail.isEmpty {
                    HStack { Text("Ключ сохранён, оканчивается на \(tail)"); Spacer(); Button("Убрать") { save("") } }
                } else {
                    HStack {
                        SecureField("Ключ", text: $key).textFieldStyle(.roundedBorder)
                        Button("Сохранить") { save(key) }.disabled(key.trimmingCharacters(in: .whitespaces).isEmpty)
                        Button("Где взять ключ") { store.send("open_reputation_page", ["page": "proxycheckKey"]) }.buttonStyle(.link)
                    }
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
        }
        .frame(height: 460)
    }

    private func save(_ k: String) {
        Task { if let r: Reputation = await store.request("set_reputation_key", ["key": k]) { store.reputation = r; key = "" } }
    }
}

struct OwnDomains: View {
    var store: Store
    var done: () -> Void
    @State private var text = ""
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("По одному в строке, поддомены подойдут сами").foregroundStyle(Palette.text2)
            TextEditor(text: $text).font(.body.monospaced()).scrollContentBackground(.hidden)
                .frame(height: 220).card(10).accessibilityLabel("Свои адреса")
            HStack {
                Spacer()
                Button("Сохранить") {
                    Task { if await store.change("set_extra_domains", ["text": text], done: "Свои адреса сохранены") { done() } }
                }.prominent().disabled(text == store.state?.extraDomains)
            }
        }
        .onAppear { text = store.state?.extraDomains ?? "" }
    }
}

struct TrafficView: View {
    var store: Store
    @State private var bySite = false
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            let s = store.stats
            HStack(spacing: 24) {
                stat("Скачано", Words.bytes(s?.totalDown ?? 0))
                stat("Отправлено", Words.bytes(s?.totalUp ?? 0))
                stat("Открыто сейчас", "\(s?.active ?? 0)")
            }
            Picker("Что показать", selection: $bySite) { Text("Соединения").tag(false); Text("Сайты").tag(true) }
                .pickerStyle(.segmented).labelsHidden().fixedSize()
            ScrollView {
                LazyVStack(spacing: 6) {
                    if (s?.log ?? []).isEmpty && (s?.hosts ?? []).isEmpty {
                        Text("Здесь появятся сайты, которые откроют ваши программы").foregroundStyle(Palette.text2)
                    } else if bySite {
                        ForEach(s?.hosts ?? [], id: \.host) { h in
                            HStack {
                                Text(h.host).lineLimit(1)
                                if h.errors > 0 { Text("ошибок: \(h.errors)").font(.caption).foregroundStyle(Palette.danger) }
                                Spacer()
                                Text(Words.bytes(h.up + h.down)).monospacedDigit()
                                Text("\(h.conns)").monospacedDigit().foregroundStyle(Palette.text2).frame(width: 44, alignment: .trailing)
                            }
                        }
                    } else {
                        ForEach(Array((s?.log ?? []).enumerated()), id: \.offset) { _, l in
                            HStack {
                                Text(Words.clock(l.ts)).monospacedDigit().foregroundStyle(Palette.text2)
                                Text(l.host).lineLimit(1)
                                Spacer()
                                Text(l.error ?? l.via).font(.caption).foregroundStyle(l.error == nil ? Palette.text2 : Palette.danger).lineLimit(1)
                                Text(Words.bytes(l.up + l.down)).monospacedDigit().frame(width: 80, alignment: .trailing)
                            }.font(.callout)
                        }
                    }
                }
            }.frame(height: 280).card(12)
            Button("Сбросить счётчики") {
                store.send("reset_stats"); store.stats = nil
            }
        }
        .task { store.stats = await store.request("get_stats") }
    }
    private func stat(_ title: String, _ value: String) -> some View {
        VStack(alignment: .leading) {
            Text(title).font(.caption).foregroundStyle(Palette.text2)
            Text(value).font(.system(.title2, design: .rounded).weight(.semibold).monospacedDigit())
        }
    }
}

struct EnvVarsView: View {
    var store: Store
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Для Ollama, Antigravity 2 и других программ, которые не видят системный прокси macOS. Весь их трафик пойдёт через прокси")
                .foregroundStyle(Palette.text2).fixedSize(horizontal: false, vertical: true)
            let address = "http://127.0.0.1:\(store.state?.relayPort ?? 0)"
            ForEach(["HTTP_PROXY", "HTTPS_PROXY"], id: \.self) { name in
                HStack {
                    Text("\(name)=\(address)").monospaced().textSelection(.enabled)
                    Spacer()
                    CopyButton(text: "\(name)=\(address)", label: "Копировать \(name)")
                }.card(10)
            }
            Toggle("Задать в macOS", isOn: store.option("envVars") { $0.envVars }).toggleStyle(.switch).tint(Palette.accent)
        }
    }
}

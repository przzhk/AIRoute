# Сборка AIRoute 2 (можно на Linux)

1. sing-box (из исходников, Go 1.24+):
   GOOS=windows GOARCH=amd64 CGO_ENABLED=0 go install -trimpath -ldflags "-s -w" -tags "with_quic,with_utls,with_gvisor,with_wireguard" github.com/sagernet/sing-box/cmd/sing-box@v1.14.10
   Положите sing-box.exe в src-tauri/binaries/sing-box-x86_64-pc-windows-gnu.exe
2. Окно (Leptos, собирается в WASM): rustup target add wasm32-unknown-unknown, Trunk 0.22+ и Tauri CLI 2 (cargo install --locked trunk tauri-cli или готовые файлы из их релизов на GitHub).
   Отдельно собирать не нужно: шаг 4 сам вызывает trunk. Только окно: cd app && trunk build --release --cargo-profile wasm-release
   Посмотреть окно в обычном браузере без программы: cd app && trunk serve --features demo, адрес http://localhost:5173/?demo=online (параметры — в app/src/demo/mod.rs).
3. Подпись обновлений: TAURI_SIGNING_PRIVATE_KEY = содержимое airoute-updater.key (открытый ключ уже в src-tauri/tauri.conf.json).
   Храните копию закрытого ключа отдельно: без него установленные программы не примут обновление. С 2.2.0 ключ новый, поэтому 2.1.2 и старше обновляются установщиком вручную.
4. rustup target add x86_64-pc-windows-gnu; нужны mingw-w64 и nsis (на Linux ещё libayatana-appindicator3-dev).
   В корне: cargo tauri build --target x86_64-pc-windows-gnu --bundles nsis
   Сторож airoute-guard.exe собирается вместе с программой и попадает в установщик сам.
   Версия с консолью (сначала соберите окно, шаг 2): cargo build --release -p airoute --target x86_64-pc-windows-gnu --features console,tauri/custom-protocol
Тесты ядра: cargo test -p airoute-core
Тесты программы и сторожа (Windows): cargo test -p airoute. Сторож проверяется на подставных программах, настройки Windows не меняются.
Тесты окна: cargo test -p airoute-ui -p airoute-contract --features airoute-ui/demo
   С настоящим sing-box: SINGBOX=путь/к/sing-box cargo test -p airoute-core --test e2e --test singbox_life -- --include-ignored

Выпуск новой версии на GitHub
1. Поднимите version в src-tauri/tauri.conf.json и в Cargo.toml всех пакетов (src-tauri, core, contract, app), соберите установщик (шаг 4) с ключом подписи.
2. Создайте релиз vX.Y.Z и приложите два файла:
   - AIRoute-setup.exe — установщик из target/x86_64-pc-windows-gnu/release/bundle/nsis/ (переименованный);
   - latest.json — по образцу ниже, signature = содержимое файла .sig рядом с установщиком.
   {"version":"X.Y.Z","notes":"что нового","pub_date":"2026-12-20T00:00:00Z",
    "platforms":{"windows-x86_64":{"signature":"…","url":"https://github.com/przzhk/AIRoute/releases/download/vX.Y.Z/AIRoute-setup.exe"}}}
Программа сама берёт releases/latest/download/latest.json и предлагает обновиться. Приватный ключ в репозиторий не кладите.

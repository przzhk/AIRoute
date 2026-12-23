<p align="center">
  <img src="docs/banner.png" alt="AIRoute: ИИ-программы через прокси одной кнопкой" width="100%">
</p>

<p align="center">
  <a href="https://github.com/przzhk/AIRoute/releases/latest/download/AIRoute-setup.exe"><img src="https://img.shields.io/badge/Скачать_для_Windows-c8ff3d?style=for-the-badge&labelColor=c8ff3d&color=c8ff3d" alt="Скачать для Windows"></a>
  <a href="https://github.com/przzhk/AIRoute/releases/latest"><img src="https://img.shields.io/github/v/release/przzhk/AIRoute?style=for-the-badge&label=%D0%B2%D0%B5%D1%80%D1%81%D0%B8%D1%8F&color=7b4dff&labelColor=1a1626" alt="Версия"></a>
</p>

<p align="center"><b>Claude, ChatGPT, Codex и Antigravity — через твой прокси. Всё остальное — напрямую.</b></p>

---

## Установка

**Скачать:** [AIRoute-setup.exe](https://github.com/przzhk/AIRoute/releases/latest/download/AIRoute-setup.exe), открыть, готово.

**Или одной командой** (PowerShell, Win + X → «Терминал»):

```powershell
irm https://raw.githubusercontent.com/przzhk/AIRoute/main/install.ps1 | iex
```

Скачает, установит и запустит. Права администратора не нужны.

> Если Windows покажет «Windows защитил ваш компьютер», нажми «Подробнее» → «Выполнить в любом случае».

## Как пользоваться

При первом запуске откроется быстрая настройка из четырёх шагов:

1. Вставь прокси: `адрес:порт:логин:пароль`, `socks5://…` или ссылку `vless://…`. AIRoute сразу проверит связь.
2. Отметь программы, которые пойдут через прокси.
3. Выбери автозапуск, уведомления и тему.
4. Нажми на переключатель. Если Claude или ChatGPT уже открыты, перезапусти их здесь же.

Пройти её заново можно в **Настройках** → «Быстрая настройка».

Всё. Окно сворачивается в трей, AIRoute работает в фоне. Включил или выключил — обнови уже открытые вкладки: открытые соединения идут прежним путём.

## Как это работает

```
Claude · ChatGPT · Codex · Antigravity · Cursor  ──▶  AIRoute  ──▶  твой прокси  ──▶  ИИ-сервисы
YouTube · банки · игры · всё остальное  ─────────────────────────────────────────▶  напрямую
```

AIRoute пускает через прокси только адреса ИИ-сервисов: и из их программ, и с их сайтов в любом браузере, который берёт настройки прокси Windows. Телеметрию и рекламу этих сервисов он отклоняет. Остальной интернет не трогает, поэтому ничего не тормозит. Выключил — Windows вернулась как была.

<p align="center">
  <img src="docs/apps.png" width="49%"> <img src="docs/home-light.png" width="49%">
</p>

## Что умеет

- Прокси **HTTP, SOCKS5 и VLESS** (Reality, TLS, WebSocket, gRPC)
- **Несколько прокси**: если один упал, переключается на следующий сам
- Показывает **страну, IP, задержку и скорость**, проверяет доступ к Claude, ChatGPT и Google
- Настраивает **Claude Code** и **Codex CLI** в терминале, программу **ChatGPT** и редактор **Antigravity IDE**
- Отдельный переключатель «через прокси / напрямую» для каждой программы
- Gemini и AI Studio в браузере включаются вместе с Antigravity
- Готовые наборы: Cursor, Perplexity, Midjourney, Grok, Copilot и другие
- **Обновляется сама** из этого репозитория
- Светлая и тёмная тема, мини-окно у трея, автозапуск с Windows

## Программы с особенностями

- **ChatGPT и Codex.** Внутренний `codex.exe` программы ChatGPT не читает системную настройку прокси Windows. Поэтому, пока ChatGPT идёт через прокси или включён переключатель Codex CLI, AIRoute держит три строки в `%USERPROFILE%\.codex\.env` и помечает их `# AIRoute`; остальные строки файла не меняет и никуда не копирует. После включения или выключения AIRoute один раз перезапусти ChatGPT и Codex: запущенная копия держит прежний адрес. Поставил ChatGPT позже AIRoute — перезапусти сначала AIRoute, потом ChatGPT. Команды, которые запускает агент Codex, получают тот же прокси. Если `CODEX_HOME` указывает в другую папку, она не покрыта. Это поведение прочитано в исходном коде Codex и проверено до входа в аккаунт.
- **Antigravity IDE** получает прокси через свои настройки; после переключения перезапусти редактор.
- **Antigravity 2** (`language_server.exe`) пойдёт через прокси только с переключателем «Переменные HTTP_PROXY и HTTPS_PROXY».
- **Cursor CLI** сам `HTTPS_PROXY` не читает: кроме переключателя переменных задай `NODE_USE_ENV_PROXY=1`.

## Обновления

AIRoute проверяет новые версии при запуске и раз в 6 часов. Когда выйдет новая, в окне появится кнопка **«Обновить»**. Обновления подписаны, поэтому подменить их нельзя.

## Если что-то не так

- **Не открывается:** пришли файл `%APPDATA%\AIRoute\startup.log` в [Issues](https://github.com/przzhk/AIRoute/issues).
- **Все ИИ-сайты вдруг показывают ошибку прокси:** скорее всего, AIRoute аварийно закрылась. Открой её снова. Пока программы нет, её второй процесс `airoute.exe` не даёт браузерам открыть эти сайты напрямую, а остальные сайты работают.
- **Программа не идёт через прокси:** перезапусти её кнопкой на вкладке «Программы».
- **Убрать всё:** «Настройки» → «Выключить всё», потом удалить AIRoute в «Приложениях» Windows.

---

<sub>Windows 10 и 11 (x64). Сделано на Rust и Tauri. Для VLESS внутри идёт <a href="https://github.com/SagerNet/sing-box">sing-box</a> (GPL-3.0), для стеклянного переключателя — <a href="https://github.com/bilalgursen/liquid-glass">Liquid Glass</a> (MIT). Логотипы программ принадлежат их владельцам. Сборка из исходников — в <a href="BUILD.md">BUILD.md</a>.</sub>

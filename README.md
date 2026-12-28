<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/hero-dark.svg">
    <img src="docs/readme/hero-light.svg" alt="AIRoute: ИИ идёт через прокси, всё остальное напрямую" width="100%">
  </picture>
</p>

<br>

<p align="center">
  <a href="https://github.com/przzhk/AIRoute/releases/latest/download/AIRoute-setup.exe"><img src="docs/readme/download-win.svg" alt="Скачать для Windows" width="274" height="52"></a>
  &nbsp;&nbsp;&nbsp;
  <a href="https://github.com/przzhk/AIRoute/releases/download/v2.8.0/AIRoute-mac.dmg"><img src="docs/readme/download-mac.svg" alt="Скачать для Mac (бета)" width="288" height="52"></a>
</p>

<p align="center">
  <a href="https://github.com/przzhk/AIRoute/releases/latest"><img src="https://img.shields.io/github/v/release/przzhk/AIRoute?style=flat-square&label=%D0%B2%D0%B5%D1%80%D1%81%D0%B8%D1%8F&color=7b4dff&labelColor=1a1626" alt="Версия"></a>
</p>

<br>

<p align="center">
  <a href="#как-выглядит"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/nav-look-dark.svg"><img src="docs/readme/nav-look-light.svg" alt="Как выглядит" width="124" height="34"></picture></a>
  &nbsp;
  <a href="#как-это-работает"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/nav-how-dark.svg"><img src="docs/readme/nav-how-light.svg" alt="Как работает" width="123" height="34"></picture></a>
  &nbsp;
  <a href="#установка"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/nav-install-dark.svg"><img src="docs/readme/nav-install-light.svg" alt="Установка" width="102" height="34"></picture></a>
  &nbsp;
  <a href="#защита-от-утечки"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/nav-guard-dark.svg"><img src="docs/readme/nav-guard-light.svg" alt="Защита" width="83" height="34"></picture></a>
  &nbsp;
  <a href="#свой-сервер"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/nav-server-dark.svg"><img src="docs/readme/nav-server-light.svg" alt="Свой сервер" width="118" height="34"></picture></a>
  &nbsp;
  <a href="#если-не-работает"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/nav-help-dark.svg"><img src="docs/readme/nav-help-light.svg" alt="Не работает?" width="123" height="34"></picture></a>
</p>

<br>

## Как выглядит

<p align="center">
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/label-win-dark.svg"><img src="docs/readme/label-win-light.svg" alt="Windows" width="133" height="38"></picture>
</p>
<p align="center">
  <img src="docs/readme/demo-windows.gif" alt="AIRoute на Windows: включение, затем прокси перестаёт отвечать, и программы ИИ замирают" width="88%">
</p>

<br>

<p align="center">
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/label-mac-dark.svg"><img src="docs/readme/label-mac-light.svg" alt="Mac (бета)" width="146" height="38"></picture>
</p>
<p align="center">
  <img src="docs/readme/demo-mac.gif" alt="AIRoute на Mac (бета): главный экран, прокси и программы" width="88%">
</p>

<p align="center"><sub>Записи сделаны в демо-режиме: адреса и цифры выдуманы.</sub></p>

<br>

## Как это работает

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/route-dark.svg">
  <img src="docs/readme/route-light.svg" alt="Claude, ChatGPT, Grok Build и Antigravity идут через AIRoute и твой прокси к ИИ-сервисам. Рекламу и телеметрию этих сервисов AIRoute отклоняет. YouTube, банки и игры идут напрямую" width="100%">
</picture>

Через прокси идут только адреса ИИ-сервисов: из их программ и с их сайтов в браузере, который берёт системные настройки прокси. Выключил AIRoute, и прежние настройки вернулись. [Список адресов](docs/addresses.md).

<br>

## Установка

<table>
  <tr>
    <th width="33%">1. Скачай</th>
    <th width="33%">2. Вставь прокси</th>
    <th width="33%">3. Включи</th>
  </tr>
  <tr>
    <td valign="top">Кнопка выше. Windows 10 и 11 (x64) или Mac на Apple M1 и новее с macOS 26+.</td>
    <td valign="top">HTTP, SOCKS5, VLESS или Hysteria2. Нет прокси, но есть сервер? <a href="#свой-сервер">AIRoute настроит его</a>.</td>
    <td valign="top">Отметь программы и включи. Запущенные Claude и ChatGPT перезапусти. После включения и выключения обнови открытые вкладки.</td>
  </tr>
</table>

<details>
<summary><b>Windows или Mac не даёт запустить</b></summary>

**Windows** пишет «Windows защитил ваш компьютер»: нажми «Подробнее», затем «Выполнить в любом случае».

**Mac:** открой AIRoute-mac.dmg и перетащи AIRoute в «Программы». macOS скажет, что не может проверить приложение. Открой «Системные настройки» → «Конфиденциальность и безопасность» и нажми «Всё равно открыть».

</details>

<details>
<summary><b>Windows: установить одной командой</b></summary>

Открой PowerShell (Win + X → «Терминал») и вставь:

```powershell
irm https://raw.githubusercontent.com/przzhk/AIRoute/main/install.ps1 | iex
```

Команда скачает, установит и запустит AIRoute. Права администратора не нужны.

</details>

> [!WARNING]
> **Mac-версия пока бета: на настоящей системе она не проверена.** Перед первым включением отключи VPN и выключи в настройках «Замораживать программы». Автообновления нет, новую версию скачивай отсюда.

<details>
<summary><b>Mac: настройки сети остались не на месте</b></summary>

Закрой AIRoute и выполни в Терминале:

```bash
/Applications/AIRoute.app/Contents/MacOS/airoute-backend release
```

После этой команды ИИ-сервисы подключаются напрямую, с твоего настоящего адреса.

</details>

<br>

## Защита от утечки

Если прокси пропал или вышел там, где ИИ-сервисы не работают, AIRoute не пускает их в обход.

**Этот раздел про Windows.** На Mac защита на настоящей системе не проверена.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/protection-dark.svg">
  <img src="docs/readme/protection-light.svg" alt="Пока прокси работает, всё открыто. Прокси пропал или вышел в России: программы ИИ замирают, их сайты закрыты. Прокси вернулся: программы продолжают, сайты открываются" width="100%">
</picture>

- Замирают Claude, ChatGPT, Grok Build, Antigravity, Claude Code и Codex CLI. Несохранённое остаётся в памяти.
- Браузеры не замирают. В них закрываются только адреса ИИ.
- Программы, запущенные от имени администратора, тоже не замирают. Сервисы для них всё равно закрыты.
- Разморозить программы можно кнопкой. Сервисы при этом останутся закрытыми.

<p align="center">
  <img src="docs/guard.png" alt="Окно AIRoute: прокси вышел в России, Claude и ChatGPT заморожены" width="70%">
</p>

### Где защита не работает

- **AIRoute выключен тобой.** Система работает так, будто его нет.
- **Голос в ChatGPT.** Он идёт мимо HTTP-прокси и может уйти с твоего настоящего адреса. Если это важно, не включай голосовой режим.
- **Прокси меняет адрес на каждом соединении.** Проверка страны становится выборочной.
- **Страну не назвала ни одна служба проверки,** и подтверждённой раньше не было. AIRoute пропускает соединения и пишет об этом в окне.
- **Программы из автозапуска Windows** могут стартовать раньше AIRoute. Убери их оттуда, а AIRoute добавь. Открывай их, когда значок AIRoute уже в трее.

[Все ограничения и как устроена защита](docs/protection.md).

<br>

## Что умеет

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/works-dark.svg">
  <img src="docs/readme/works-light.svg" alt="Программы ИИ: Claude, ChatGPT, Grok Build, Antigravity, Claude Code, Codex CLI. Готовые наборы адресов в Windows-версии: Perplexity, Midjourney, Grok, GitHub Copilot, Mistral, ElevenLabs, Suno, Notion AI, Spotify" width="100%">
</picture>

Здесь описана Windows-версия.

<table>
  <tr>
    <td width="50%" valign="top"><img src="docs/readme/icon-proxy.svg" width="32" alt=""><br><b>Любой прокси</b><br>HTTP, SOCKS5, VLESS (Reality, TLS, WebSocket, gRPC), Hysteria2.</td>
    <td width="50%" valign="top"><img src="docs/readme/icon-backup.svg" width="32" alt=""><br><b>Запасные прокси</b><br>Упал основной: перейдёт на другой с подходящей страной, потом вернётся.</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/readme/icon-server.svg" width="32" alt=""><br><b>Свой сервер</b><br>Нужны адрес и пароль. Прокси на нём AIRoute поставит сама.</td>
    <td valign="top"><img src="docs/readme/icon-install.svg" width="32" alt=""><br><b>Ставит программы</b><br>Claude, ChatGPT, Antigravity, Grok Build, Claude Code и Codex CLI.</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/readme/icon-check.svg" width="32" alt=""><br><b>Проверка прокси</b><br>Страна, IP, задержка, скорость и <a href="docs/reputation.md">репутация адреса</a>.</td>
    <td valign="top"><img src="docs/readme/icon-tray.svg" width="32" alt=""><br><b>Работает в трее</b><br>Мини-окно, автозапуск, обновления, светлая и тёмная тема.</td>
  </tr>
</table>

Есть переключатель «через прокси или напрямую» для каждой программы и готовые наборы: Perplexity, Midjourney, Grok, Copilot и другие. [Подробнее о программах](docs/apps.md).

<br>

## Свой сервер

Нужен VPS с Debian или Ubuntu в стране, где работают ИИ-сервисы.

1. «Прокси» → «Добавить» → «Свой сервер». Впиши адрес и пароль или вставь письмо хостинга целиком.
2. AIRoute покажет план. Без твоего согласия на сервере ничего не ставится.
3. Согласись. AIRoute поставит прокси, проверит его и добавит в список.

**Пароль от сервера не сохраняется.** [Что именно ставится и как убрать](docs/server.md).

<p align="center">
  <img src="docs/server.png" alt="План настройки сервера: система, что поставится, порт и отпечаток" width="60%">
</p>

<br>

## Если не работает

<details>
<summary><b>AIRoute не открывается (Windows)</b></summary>

Пришли файл `%APPDATA%\AIRoute\startup.log` в [Issues](https://github.com/przzhk/AIRoute/issues). Сначала просмотри его: Issues видят все. `service.log` из той же папки целиком не выкладывай, в нём адрес прокси и имена сайтов.

</details>

<details>
<summary><b>Все ИИ-сайты показывают ошибку прокси (Windows)</b></summary>

Скорее всего, AIRoute аварийно закрылась. Открой её снова. Пока она закрыта, сторож `airoute-guard.exe` не даёт браузерам открыть ИИ-сайты напрямую. Остальные сайты работают.

</details>

<details>
<summary><b>Программа идёт мимо прокси</b></summary>

Перезапусти её кнопкой на вкладке «Программы». Для Antigravity, Grok Build и Cursor CLI есть [отдельные шаги](docs/apps.md).

</details>

<details>
<summary><b>Хочу всё удалить</b></summary>

**Windows:** «Настройки» → «Выключить всё», затем удали AIRoute в «Приложениях» Windows. Прокси на своём сервере удаляется отдельно: [как](docs/server.md).

**Mac:** выключи «Запускать при входе в macOS», выйди из AIRoute (⌘Q), выполни команду `release` из раздела [«Установка»](#установка) и удали приложение.

</details>

---

<sub>Rust и Tauri, на Mac интерфейс на SwiftUI. Для VLESS и Hysteria2 внутри <a href="https://github.com/SagerNet/sing-box">sing-box</a> (GPL-3.0). Названия и логотипы программ принадлежат их владельцам. Иконки программ: <a href="app/assets/apps/icons-credits.json">источники и лицензии</a>. <a href="BUILD.md">Сборка из исходников</a>.</sub>

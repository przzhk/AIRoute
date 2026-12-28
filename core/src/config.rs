//! Настройки программы (%APPDATA%\AIRoute\config.json, на macOS — ~/Library/Application Support/AIRoute).

use crate::hosts::{GROUPS, OLD_GEMINI};
use crate::proxy::{looks_like_host, Proxy};
use airoute_contract::MAX_CHECK_MIN;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

pub const APP_NAME: &str = "AIRoute";
pub const NO_PROXY_LIST: &str = "localhost,127.0.0.1,::1";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProxyEntry {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub proxy: Proxy,
}

/// Сервер, настроенный программой. Паролей и ключей здесь нет: для уборки с сервера вход спрашивается заново.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ServerRecord {
    pub id: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// Отпечаток ключа сервера: другой ключ останавливает вход до отправки пароля.
    pub fingerprint: String,
    pub proxies: Vec<String>,
}

impl ServerRecord {
    /// Тот же вход SSH: пользователь может быть другим, сервер тот же.
    pub fn at(&self, host: &str, port: u16) -> bool {
        self.port == port && self.host.eq_ignore_ascii_case(host)
    }
}

/// Что было включено, кроме главного выключателя, до паузы главной кнопкой.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Paused {
    pub antigravity: bool,
    pub env_vars: bool,
    /// Claude Code и Codex CLI из паузы версии до 2.5: migrate переносит их в группы и стирает.
    old_claude: bool,
    old_codex: bool,
}

impl Serialize for Paused {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        [self.antigravity, self.env_vars].serialize(s)
    }
}

impl<'de> Deserialize<'de> for Paused {
    /// До 2.5 запись была [claude, codex, antigravity, env], с 2.5 — [antigravity, env].
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match Vec::<bool>::deserialize(d)?[..] {
            [antigravity, env_vars] => Ok(Paused { antigravity, env_vars, ..Paused::default() }),
            [old_claude, old_codex, antigravity, env_vars] => Ok(Paused { antigravity, env_vars, old_claude, old_codex }),
            _ => Err(serde::de::Error::custom("paused_integrations: неизвестная запись")),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Прежнее поле одной версии на Go: при чтении переносится в proxies.
    #[serde(skip_serializing)]
    pub proxy: Option<Proxy>,
    pub proxies: Vec<ProxyEntry>,
    pub active: String,
    pub failover: bool,
    /// Прокси, выбранный человеком, пока программа сама работает через запасной. Пусто, если запасной не нужен.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub home_proxy: String,
    pub relay_port: u16,
    pub groups: BTreeMap<String, bool>,
    pub presets: BTreeMap<String, bool>,
    pub extra_domains: Vec<String>,
    /// Главный выключатель. Claude Code и Codex CLI подключаются вместе с ним и своей группой адресов.
    pub system_pac: bool,
    /// Прежние переключатели Claude Code и Codex CLI (до 2.5). Есть только в старых файлах: по ним migrate
    /// понимает, что файл старый, и переносит выбор в группы. Не записываются.
    #[serde(rename = "claude_code", skip_serializing)]
    pub old_claude_code: Option<bool>,
    #[serde(rename = "codex_cli", skip_serializing)]
    pub old_codex_cli: Option<bool>,
    #[serde(rename = "antigravity_settings")]
    pub antigravity: bool,
    pub env_vars: bool,
    /// Только для паузы главной кнопкой. Индивидуальные переключатели остаются независимыми.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused_integrations: Option<Paused>,
    pub autostart: bool,
    pub auto_check_min: u32,
    pub notify: bool,
    /// Не пускать сервисы ИИ в сеть, пока прокси не работает или вышел в запрещённой стране.
    pub protect: bool,
    /// Замораживать при этом сами программы.
    pub freeze: bool,
    pub theme: String,
    /// Ключ proxycheck.io, если человек его ввёл. В файле лежит защищённым, как пароли прокси.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub proxycheck_key: String,
    pub token: String,
    /// Мастер первой настройки пройден или пропущен.
    pub setup_done: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<ServerRecord>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            proxy: None,
            proxies: vec![],
            active: String::new(),
            failover: true,
            home_proxy: String::new(),
            relay_port: 0,
            groups: GROUPS.iter().map(|g| (g.id.to_string(), true)).collect(),
            presets: BTreeMap::new(),
            extra_domains: vec![],
            system_pac: false,
            old_claude_code: None,
            old_codex_cli: None,
            antigravity: false,
            env_vars: false,
            paused_integrations: None,
            autostart: false,
            auto_check_min: 10,
            notify: true,
            protect: true,
            freeze: true,
            theme: "system".into(),
            proxycheck_key: String::new(),
            token: String::new(),
            setup_done: false,
            servers: vec![],
        }
    }
}

/// Защищает запись файла.
static LOCK: Mutex<()> = Mutex::new(());
/// Защищает всю цепочку «прочитать → изменить → сохранить», чтобы правки не терялись.
static UPDATE: Mutex<()> = Mutex::new(());

pub fn app_dir() -> PathBuf {
    let base = std::env::var_os("AIROUTE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .unwrap_or_else(|| home_dir().join(if cfg!(target_os = "macos") { "Library/Application Support" } else { ".config" }));
    let d = base.join(APP_NAME);
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    app_dir().join("config.json")
}
/// Последняя удачная копия настроек: из неё они восстанавливаются, если config.json испорчен.
fn good_copy_path() -> PathBuf {
    app_dir().join("config.json.bak")
}
pub fn log_path() -> PathBuf {
    app_dir().join("service.log")
}

impl Config {
    /// Главная кнопка. Выключение запоминает Antigravity и переменные окружения, включение их возвращает.
    pub fn power(&mut self, on: bool) {
        if !on {
            if self.any_feature() {
                self.paused_integrations = Some(Paused { antigravity: self.antigravity, env_vars: self.env_vars, ..Paused::default() });
            }
            self.antigravity = false;
            self.env_vars = false;
        } else if let Some(saved) = self.paused_integrations.take() {
            self.antigravity = saved.antigravity;
            self.env_vars = saved.env_vars;
        }
        self.system_pac = on;
    }

    pub fn load() -> Result<Config, String> {
        let _g = crate::lock(&LOCK);
        match std::fs::read(config_path()) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("не удалось прочитать config.json: {e}")),
            Ok(b) => Config::parse(&b).map(|(c, lost)| {
                LOCKED.store(lost, std::sync::atomic::Ordering::SeqCst);
                c
            }),
        }
    }

    /// Настройки из байтов config.json и число секретов, которые не расшифровались.
    fn parse(b: &[u8]) -> Result<(Config, usize), String> {
        // «Блокнот» ставит в начало файла метку UTF-8 — это не порча
        let mut c: Config = serde_json::from_slice(b.strip_prefix("\u{feff}".as_bytes()).unwrap_or(b))
            .map_err(|e| format!("config.json повреждён и не читается: {e}"))?;
        if c.groups.is_empty() {
            c.groups = Config::default().groups;
        }
        c.migrate();
        if let Some(p) = c.proxy.take() {
            if c.proxies.is_empty() {
                c.proxies.push(ProxyEntry { id: new_id(), name: "Основной".into(), proxy: p });
            }
        }
        let lost = c.reveal();
        if !c.proxies.iter().any(|e| e.id == c.active) {
            c.active = c.proxies.first().map(|e| e.id.clone()).unwrap_or_default();
        }
        Ok((c, lost))
    }

    /// Расшифровывает секреты. Нерасшифрованный остаётся пустым — такой прокси неполный, остальные работают.
    /// Возвращает, сколько не вышло.
    fn reveal(&mut self) -> usize {
        let mut lost = 0;
        for proxy in self.proxies.iter_mut().map(|e| &mut e.proxy).chain(self.proxy.as_mut()) {
            for secret in secrets(proxy) {
                let open = crate::platform::unprotect(secret);
                lost += usize::from(open.is_empty() && secret.starts_with("dpapi:"));
                *secret = open;
            }
        }
        // без ключа всё работает, поэтому нерасшифрованный не считается
        self.proxycheck_key = crate::platform::unprotect(&self.proxycheck_key);
        lost
    }

    /// Проверка настроек при запуске. Испорченный файл откладывается в config.broken-<дата>.json, на его место
    /// встаёт последняя удачная копия, а без неё — настройки по умолчанию. Ok(Some) — что об этом сказать человеку.
    /// Err — файл сейчас не читается (это не порча): ничего не тронуто, и запускаться с чужими настройками нельзя.
    pub fn recover() -> Result<Option<String>, String> {
        let _g = crate::lock(&LOCK);
        let path = config_path();
        let Some(bytes) = read_patiently(&path)? else { return Ok(None) };
        match Config::parse(&bytes) {
            Ok((c, 0)) => {
                // 2.7.0 хранила UUID и пароли ссылок открыто: такой файл (и его копия) переписывается сразу
                if has_open_secrets(&bytes) {
                    drop(_g);
                    // не вышло — повторится при следующем запуске
                    let _ = c.save();
                    return Ok(None);
                }
                if std::fs::read(good_copy_path()).ok().as_ref() != Some(&bytes) {
                    let _ = crate::owned::write_atomic(&good_copy_path(), &bytes);
                }
                Ok(None)
            }
            Ok((_, _)) => {
                // при первом же сохранении зашифрованное пропадёт, поэтому копия файла остаётся
                let aside = set_aside(&bytes)?;
                let why = if cfg!(target_os = "macos") {
                    "macOS не дала расшифровать часть паролей прокси (нет доступа к ключу в Связке ключей или настройки перенесены \
                     с другого компьютера). Сохранённые пароли не стираются: разрешите доступ и перезапустите AIRoute"
                } else {
                    "Windows не смогла расшифровать часть паролей прокси (сменили пароль учётной записи или перенесли профиль)"
                };
                Ok(Some(format!(
                    "{why}. Введите их заново: такие прокси помечены как неполные. Прежний файл настроек сохранён: {}",
                    aside.display()
                )))
            }
            Err(e) => {
                // занятая копия — не отсутствие копии: ошибка здесь, пока ничего не тронуто
                let good = read_patiently(&good_copy_path())?.filter(|b| Config::parse(b).is_ok());
                let aside = set_aside(&bytes)?;
                let restored = match good {
                    Some(good) => {
                        crate::owned::write_atomic(&path, &good)?;
                        "Настройки восстановлены из последней удачной копии."
                    }
                    None => {
                        std::fs::remove_file(&path).map_err(|e| format!("не удалось убрать {}: {e}", path.display()))?;
                        "Удачной копии нет, поэтому настройки начаты заново: добавьте прокси."
                    }
                };
                Ok(Some(format!("{e}\n\n{restored} Испорченный файл сохранён: {}", aside.display())))
            }
        }
    }

    /// Перенос старых настроек. Ради него файл не переписывается: перенос повторяется при каждом чтении
    /// (и при загрузке из файла), пока настройки не сохранят по другому поводу, поэтому должен давать тот же
    /// итог при повторе.
    fn migrate(&mut self) {
        self.migrate_gemini();
        self.migrate_tools();
        self.auto_check_min = self.auto_check_min.min(MAX_CHECK_MIN);
    }

    /// Набор «Gemini» убран: его адреса теперь в группе antigravity. Если он был включён, а группа нет,
    /// адреса переезжают в «Свои адреса», чтобы выбор не пропал.
    fn migrate_gemini(&mut self) {
        // пустой список групп load заменяет на все включённые
        let group_on = self.groups.is_empty() || self.groups.get("antigravity") == Some(&true);
        if self.presets.remove("gemini") == Some(true) && !group_on {
            for d in OLD_GEMINI {
                if !self.extra_domains.iter().any(|x| normalize_domain(x).as_deref() == Some(d)) {
                    self.extra_domains.push(d.to_string());
                }
            }
        }
    }

    /// 2.5: у программы один переключатель. Прежние отдельные настройки Claude Code и Codex CLI переходят
    /// в группы claude и openai.
    ///
    /// Раньше любое подключение работало и без главного выключателя, а теперь без него снимается всё.
    /// Поэтому, если в старом файле что-то было подключено без него (и это не пауза), главный выключатель
    /// включается, а включёнными остаются только группы, нужные этим подключениям. С переменными окружения
    /// группы не меняются: через них шли все включённые адреса.
    fn migrate_tools(&mut self) {
        let (claude, codex) = (self.old_claude_code.take(), self.old_codex_cli.take());
        let old_file = claude.is_some() || codex.is_some();
        let (claude, codex) = (claude == Some(true), codex == Some(true));
        let (paused_claude, paused_codex) = match &mut self.paused_integrations {
            Some(p) => (std::mem::take(&mut p.old_claude), std::mem::take(&mut p.old_codex)),
            None => (false, false),
        };
        let without_main = old_file && !self.system_pac && self.paused_integrations.is_none() && (claude || codex || self.antigravity || self.env_vars);
        if without_main && !self.env_vars {
            self.groups = GROUPS.iter().map(|g| (g.id.to_string(), false)).collect();
            self.presets.values_mut().for_each(|on| *on = false);
        }
        let needed = [("claude", claude || paused_claude), ("openai", codex || paused_codex), ("antigravity", without_main && self.antigravity)];
        for (id, _) in needed.iter().filter(|(_, needed)| *needed) {
            if self.groups.is_empty() {
                self.groups = Config::default().groups;
            }
            self.groups.insert(id.to_string(), true);
        }
        self.system_pac |= without_main;
    }

    pub fn save(&self) -> Result<(), String> {
        let _g = crate::lock(&LOCK);
        let mut disk = self.clone();
        for e in disk.proxies.iter_mut() {
            for secret in secrets(&mut e.proxy) {
                *secret = crate::platform::try_protect(secret)?;
            }
        }
        disk.proxycheck_key = crate::platform::try_protect(&disk.proxycheck_key)?;
        #[cfg(not(windows))]
        disk.keep_locked_secrets()?;
        let body = serde_json::to_vec_pretty(&disk).map_err(|e| e.to_string())?;
        crate::owned::write_atomic(&config_path(), &body)?;
        // настройки уже сохранены: без копии всё работает, поэтому её неудача — не ошибка
        let _ = crate::owned::write_atomic(&good_copy_path(), &body);
        Ok(())
    }

    /// Связка ключей может не отдать ключ, и секреты загружаются пустыми. Пустое не должно затереть сохранённое:
    /// у прокси с тем же адресом, которому секрета не хватает, остаётся зашифрованное из файла.
    #[cfg(not(windows))]
    fn keep_locked_secrets(&mut self) -> Result<(), String> {
        let bytes = match std::fs::read(config_path()) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("не удалось прочитать config.json: {e}")),
        };
        let Ok(old) = serde_json::from_slice::<Config>(bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(&bytes)) else {
            return Ok(());
        };
        let locked = |s: &str| s.starts_with("dpapi:");
        for entry in self.proxies.iter_mut().filter(|e| e.proxy.incomplete()) {
            let new = &mut entry.proxy;
            // у очень старого файла один прокси без номера
            let by_id = old.proxies.iter().find(|e| e.id == entry.id).map(|e| &e.proxy);
            let Some(was) = by_id.or(old.proxy.as_ref().filter(|_| old.proxies.is_empty())) else { continue };
            let same = was.kind() == new.kind() && was.host == new.host && was.port == new.port;
            if !same || (!new.via_singbox() && was.user != new.user) {
                continue;
            }
            if new.pass.is_empty() && locked(&was.pass) {
                new.pass = was.pass.clone();
            }
            if new.via_singbox() && new.user.is_empty() && locked(&was.user) {
                new.user = was.user.clone();
            }
        }
        if self.proxycheck_key.is_empty() && locked(&old.proxycheck_key) {
            self.proxycheck_key = old.proxycheck_key;
        }
        Ok(())
    }

    /// Единственный способ изменить сохранённые настройки: читает свежую копию с диска,
    /// меняет её и сохраняет, не отпуская блокировку. Параллельные изменения не теряются.
    /// Внутри `f` нельзя делать сетевые запросы и долгие операции.
    pub fn update<T>(f: impl FnOnce(&mut Config) -> Result<T, String>) -> Result<(Config, T), String> {
        let _g = crate::lock(&UPDATE);
        let mut c = Config::load()?;
        let before = c.clone();
        c.ensure_token();
        let out = f(&mut c)?;
        if c != before {
            c.save()?;
        }
        Ok((c, out))
    }

    pub fn ensure_token(&mut self) {
        if self.token.is_empty() {
            use rand::Rng;
            let b: [u8; 16] = rand::thread_rng().gen();
            self.token = b.iter().map(|x| format!("{x:02x}")).collect();
        }
    }

    /// Прокси из списка, которые всё ещё ведут на этот сервер: исправленные вручную на другой адрес уже не его.
    pub fn server_proxies(&self, server: &ServerRecord) -> Vec<String> {
        let its = |e: &&ProxyEntry| server.proxies.contains(&e.id) && e.proxy.host.eq_ignore_ascii_case(&server.host);
        self.proxies.iter().filter(its).map(|e| e.id.clone()).collect()
    }

    /// Добавляет прокси настроенного сервера (основной первым; из ссылок — только рабочие) и запоминает сам сервер.
    /// Повторная настройка того же сервера обновляет прежние прокси, а не заводит новые.
    pub fn adopt_server(&mut self, mut server: ServerRecord, links: Vec<(Proxy, bool)>) {
        let old = self.servers.iter().position(|s| s.at(&server.host, server.port)).map(|i| self.servers.remove(i));
        let before = old.as_ref().map(|s| self.server_proxies(s)).unwrap_or_default();
        server.id = old.map_or_else(new_id, |s| s.id);
        let empty = self.proxies.is_empty();
        let free = |name: &str| !self.proxies.iter().any(|e| e.name == name);
        let mut name = "Мой сервер".to_string();
        for n in 2.. {
            if free(&name) {
                break;
            }
            name = format!("Мой сервер {n}");
        }
        for (proxy, works) in links {
            let same = |e: &ProxyEntry| (before.contains(&e.id) && e.proxy.kind() == proxy.kind()) || e.proxy.pass == proxy.pass;
            let id = match self.proxies.iter_mut().find(|e| same(e)) {
                Some(entry) => {
                    entry.proxy = proxy;
                    entry.id.clone()
                }
                None if works => {
                    // второй прокси того же сервера называется по первому, как бы тот ни переименовали
                    let first = server.proxies.first().and_then(|id| self.proxies.iter().find(|e| e.id == *id));
                    let name = first.map_or_else(|| name.clone(), |e| format!("{} · запасной путь", e.name));
                    let id = new_id();
                    self.proxies.push(ProxyEntry { id: id.clone(), name, proxy });
                    id
                }
                None => continue,
            };
            server.proxies.push(id);
        }
        if empty {
            self.active = server.proxies.first().cloned().unwrap_or_default();
        }
        self.servers.push(server);
    }

    /// Итоговый список адресов, которые идут через прокси.
    pub fn domains(&self) -> Vec<String> {
        crate::route::Rules::new(self).proxied()
    }

    pub fn active_proxy(&self) -> Option<&ProxyEntry> {
        self.proxies.iter().find(|e| e.id == self.active).or(self.proxies.first())
    }

    /// Порядок прокси для релея: активный, затем запасные (если включено).
    pub fn upstream_order(&self) -> Vec<&ProxyEntry> {
        let mut order: Vec<&ProxyEntry> = self.active_proxy().into_iter().collect();
        if self.failover {
            order.extend(self.proxies.iter().filter(|e| e.id != self.active));
        }
        order
    }

    /// Подключать ли Claude Code: вместе с главным выключателем и группой Claude.
    pub fn claude_code(&self) -> bool {
        self.group_connected("claude")
    }

    /// Подключать ли Codex CLI (.env в его папке): вместе с главным выключателем и группой ChatGPT.
    /// Тот же файл читает внутренний codex.exe программы ChatGPT, который не смотрит в PAC.
    pub fn codex_cli(&self) -> bool {
        self.group_connected("openai")
    }

    fn group_connected(&self, id: &str) -> bool {
        self.system_pac && self.groups.get(id) == Some(&true)
    }

    pub fn any_feature(&self) -> bool {
        self.system_pac || self.antigravity || self.env_vars
    }

    /// Выключает все способы подключения. Память о том, что было включено до паузы, не трогает.
    pub fn disable_integrations(&mut self) {
        self.system_pac = false;
        self.antigravity = false;
        self.env_vars = false;
    }
}

impl Config {
    /// Файл экспорта. Без `with_secrets` в нём нет паролей, UUID, ссылок подключения и ключа proxycheck.io.
    /// Внутренние поля (токен, порт релея) не попадают никогда.
    pub fn export_json(&self, with_secrets: bool) -> serde_json::Value {
        let mut c = self.clone();
        if !with_secrets {
            for e in c.proxies.iter_mut() {
                e.proxy = e.proxy.without_secrets();
            }
            c.proxycheck_key.clear();
        }
        let mut v = serde_json::to_value(&c).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            o.remove("token");
            o.remove("relay_port");
        }
        serde_json::json!({"airoute": 2, "secrets": with_secrets, "config": v})
    }

    /// Разбирает файл экспорта (новый формат или просто config.json старых версий).
    pub fn parse_import(bytes: &[u8]) -> Result<Config, String> {
        let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| format!("файл не читается: {e}"))?;
        let inner = v.get("config").cloned().unwrap_or(v);
        if !inner.is_object() {
            return Err("это не файл настроек AIRoute".into());
        }
        let mut c: Config = serde_json::from_value(inner).map_err(|e| format!("это не файл настроек AIRoute: {e}"))?;
        // копия config.json несёт секреты зашифрованными: без этого save зашифровал бы их второй раз
        c.reveal();
        c.migrate();
        Ok(c)
    }

    /// Объединяет текущие настройки с импортированными. Прокси добавляются без дублей,
    /// новые получают новые id, а активный прокси выбирается через таблицу соответствия id.
    /// Возвращает итог и число прокси, для которых нужно заново ввести пароль или ссылку.
    pub fn merge_import(&self, inc: Config) -> (Config, usize) {
        let mut out = inc.clone();
        out.proxy = None;
        out.token = self.token.clone();
        if out.proxycheck_key.is_empty() {
            out.proxycheck_key = self.proxycheck_key.clone();
        }
        out.home_proxy = String::new();
        out.relay_port = self.relay_port;
        out.setup_done = self.setup_done || inc.setup_done;
        let mut proxies = self.proxies.clone();
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        if let Some(p) = inc.proxy.clone() {
            // экспорт очень старой версии: один прокси без id
            out.proxies.insert(0, ProxyEntry { id: new_id(), name: "Основной".into(), proxy: p });
        }
        // Очищенные ссылки не идентифицируют учётную запись. Сопоставляем
        // профили по одному, сначала по исходному ID, затем по имени.
        let mut matched = std::collections::HashSet::new();
        for e in out.proxies.iter() {
            let same = |x: &ProxyEntry| {
                x.proxy.scheme == e.proxy.scheme
                    && x.proxy.host.eq_ignore_ascii_case(&e.proxy.host)
                    && x.proxy.port == e.proxy.port
                    && if e.proxy.via_singbox() && (e.proxy.incomplete() || x.proxy.incomplete()) {
                        !matched.contains(&x.id) && (x.id == e.id || x.name == e.name)
                    } else {
                        x.proxy.user == e.proxy.user
                    }
            };
            let existing = proxies.iter().position(|x| x.id == e.id && same(x))
                .or_else(|| proxies.iter().position(same));
            if let Some(index) = existing {
                let x = &mut proxies[index];
                matched.insert(x.id.clone());
                if x.proxy.incomplete() && !e.proxy.incomplete() {
                    x.proxy = e.proxy.clone();
                }
                map.insert(e.id.clone(), x.id.clone());
            } else {
                let mut n = e.clone();
                n.id = new_id();
                map.insert(e.id.clone(), n.id.clone());
                matched.insert(n.id.clone());
                proxies.push(n);
            }
        }
        let wanted = map.get(&inc.active).cloned();
        // записи о серверах указывают на прокси по новым номерам; свои записи о тех же серверах главнее
        out.servers = self.servers.clone();
        for server in &inc.servers {
            if !out.servers.iter().any(|s| s.at(&server.host, server.port)) {
                let proxies = server.proxies.iter().filter_map(|id| map.get(id).cloned()).collect();
                out.servers.push(ServerRecord { proxies, ..server.clone() });
            }
        }
        out.proxies = proxies;
        out.active = match wanted {
            Some(id) => id,
            None if out.proxies.iter().any(|e| e.id == self.active) => self.active.clone(),
            None => out.proxies.first().map(|e| e.id.clone()).unwrap_or_default(),
        };
        let incomplete = out.proxies.iter().filter(|e| e.proxy.incomplete()).count();
        (out, incomplete)
    }
}

static LOCKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Сколько паролей прокси не расшифровалось при последнем чтении настроек.
pub fn locked_secrets() -> usize {
    LOCKED.load(std::sync::atomic::Ordering::SeqCst)
}

/// Что в файле лежит зашифрованным: пароль (у прокси по ссылке это вся ссылка), а у него же и логин —
/// там UUID или пароль из ссылки.
fn secrets(p: &mut Proxy) -> impl Iterator<Item = &mut String> {
    let link = p.via_singbox();
    [Some(&mut p.pass), link.then_some(&mut p.user)].into_iter().flatten()
}

/// Есть ли в файле настроек незашифрованный секрет.
fn has_open_secrets(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    let Ok(mut c) = serde_json::from_str::<Config>(text.trim_start_matches('\u{feff}')) else { return false };
    let open = |s: &mut String| !s.is_empty() && !s.starts_with("dpapi:");
    c.proxies.iter_mut().map(|e| &mut e.proxy).chain(c.proxy.as_mut()).any(|p| secrets(p).any(open))
}

/// None — файла нет. Занятый или недоступный на миг файл (антивирус, синхронизация) читается со второго раза.
fn read_patiently(path: &std::path::Path) -> Result<Option<Vec<u8>>, String> {
    let mut left = 10;
    loop {
        match std::fs::read(path) {
            Ok(b) => return Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) if left == 0 => return Err(format!("не удалось прочитать {}: {e}", path.display())),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(200)),
        }
        left -= 1;
    }
}

/// Копия файла настроек под именем config.broken-<дата>.json: прежние копии не затираются, та же самая не повторяется.
fn set_aside(bytes: &[u8]) -> Result<PathBuf, String> {
    let date = chrono::Local::now().format("%Y-%m-%d");
    let mut n = 1;
    loop {
        let suffix = if n == 1 { String::new() } else { format!("-{n}") };
        let path = app_dir().join(format!("config.broken-{date}{suffix}.json"));
        match std::fs::read(&path) {
            Ok(old) if old != bytes => n += 1,
            Ok(_) => return Ok(path),
            Err(_) => return crate::owned::write_atomic(&path, bytes).map(|()| path),
        }
    }
}

pub fn new_id() -> String {
    use rand::Rng;
    let b: [u8; 6] = rand::thread_rng().gen();
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn normalize_domain(d: &str) -> Option<String> {
    let mut d = d.trim().to_lowercase();
    for p in ["https://", "http://", "*.", "."] {
        if let Some(r) = d.strip_prefix(p) {
            d = r.to_string();
        }
    }
    if let Some(i) = d.find(['/', ':']) {
        d.truncate(i);
    }
    // «claude.ai.» — тот же адрес
    if d.ends_with('.') {
        d.pop();
    }
    looks_like_host(&d).then_some(d)
}

pub fn relay_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn domains() {
        let mut c = Config::default();
        c.groups.insert("other".into(), false);
        c.extra_domains = vec!["https://Perplexity.ai/path".into(), "*.x.com".into(), "bad domain".into()];
        let d = c.domains().join(",");
        assert!(d.contains("perplexity.ai") && d.contains("x.com") && !d.contains("openrouter") && !d.contains("bad"), "{d}");
    }
    fn server_links(uuid: &str, works: [bool; 2]) -> Vec<(Proxy, bool)> {
        let link = |raw: String| crate::proxy::parse_proxy(&raw).unwrap();
        vec![
            (link(format!("vless://{uuid}@203.0.113.5:443?security=reality&pbk={}", "k".repeat(43))), works[0]),
            (link(format!("hysteria2://{uuid}@203.0.113.5:443")), works[1]),
        ]
    }

    fn server() -> ServerRecord {
        ServerRecord { host: "203.0.113.5".into(), port: 22, user: "root".into(), fingerprint: "SHA256:x".into(), ..Default::default() }
    }

    fn names(c: &Config) -> Vec<(&str, &str)> {
        c.proxies.iter().map(|e| (e.name.as_str(), e.proxy.scheme.as_str())).collect()
    }

    #[test]
    fn a_new_server_adds_its_working_proxies_and_the_first_becomes_active() {
        let mut c = Config::default();
        c.adopt_server(server(), server_links("aaaaaaaa-1", [true, true]));
        assert_eq!(names(&c), [("Мой сервер", "vless"), ("Мой сервер · запасной путь", "hysteria2")]);
        assert_eq!((&c.active, c.servers[0].proxies.len()), (&c.proxies[0].id, 2));
        assert!(!c.servers[0].id.is_empty());

        // только запасной рабочий — он и основной; прежний выбор при этом не меняется
        let mut c = Config::default();
        c.proxies.push(ProxyEntry { id: "own".into(), name: "Мой сервер".into(), proxy: crate::proxy::parse_proxy("1.2.3.4:80").unwrap() });
        c.active = "own".into();
        c.adopt_server(server(), server_links("aaaaaaaa-1", [false, true]));
        assert_eq!(names(&c)[1..], [("Мой сервер 2", "hysteria2")]);
        assert_eq!(c.active, "own");
    }

    #[test]
    fn a_second_setup_updates_the_same_proxies() {
        let mut c = Config::default();
        c.adopt_server(server(), server_links("aaaaaaaa-1", [true, false]));
        let (id, first) = (c.servers[0].id.clone(), c.proxies[0].id.clone());
        c.proxies[0].name = "Дом".into();
        // переустановка: новые ключи; запасной теперь тоже работает
        c.adopt_server(server(), server_links("bbbbbbbb-2", [true, true]));
        assert_eq!(names(&c), [("Дом", "vless"), ("Дом · запасной путь", "hysteria2")]);
        assert_eq!((c.servers.len(), &c.servers[0].id, &c.servers[0].proxies[0]), (1, &id, &first));
        assert!(c.proxies[0].proxy.pass.contains("bbbbbbbb-2"));
        // исправленный вручную на другой сервер прокси этому серверу больше не принадлежит
        c.proxies[0].proxy.host = "198.51.100.1".into();
        assert_eq!(c.server_proxies(&c.servers[0]), [c.proxies[1].id.clone()]);
    }

    #[test]
    fn imported_servers_point_at_the_imported_proxies() {
        let mut from = Config::default();
        from.adopt_server(server(), server_links("aaaaaaaa-1", [true, true]));
        let (merged, _) = Config::default().merge_import(from.clone());
        assert_eq!(merged.server_proxies(&merged.servers[0]).len(), 2);
        // свой же экспорт, прочитанный обратно, ничего не удваивает
        let (again, _) = merged.merge_import(from);
        assert_eq!((again.proxies.len(), again.servers.len()), (2, 1));
    }

    #[test]
    fn go_config_compatible() {
        // config.json от прежней версии на Go читается
        let j = r#"{"proxy":{"scheme":"http","host":"1.2.3.4","port":80,"user":"u","pass":"p"},"relay_port":18765,"groups":{"claude":true},"system_pal":1,"system_pac":true,"antigravity_settings":true,"token":"t"}"#;
        let c: Config = serde_json::from_str(j).unwrap();
        assert!(c.system_pac && c.antigravity && c.relay_port == 18765 && c.proxy.unwrap().user == "u");
    }
}

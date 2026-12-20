//! Настройки программы (%APPDATA%\AIRoute\config.json).

use crate::proxy::{looks_like_host, Proxy};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

pub const APP_NAME: &str = "AIRoute";
pub const NO_PROXY_LIST: &str = "localhost,127.0.0.1,::1";

#[derive(Clone, Debug, Serialize)]
pub struct Group {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    pub domains: &'static [&'static str],
}

pub const GROUPS: &[Group] = &[
    Group { id: "claude", name: "Claude", hint: "Claude для Windows и claude.ai в браузере", domains: &["anthropic.com", "claude.ai", "claude.com", "claudeusercontent.com"] },
    Group { id: "openai", name: "ChatGPT и Codex", hint: "ChatGPT, приложение Codex и chatgpt.com в браузере", domains: &["openai.com", "chatgpt.com", "oaistatic.com", "oaiusercontent.com"] },
    Group { id: "antigravity", name: "Antigravity и Gemini", hint: "Google Antigravity и Gemini API", domains: &["cloudcode-pa.googleapis.com", "daily-cloudcode-pa.googleapis.com", "generativelanguage.googleapis.com", "antigravity.google"] },
    Group { id: "other", name: "Другие ИИ-сервисы", hint: "OpenRouter, Ollama, Hugging Face", domains: &["openrouter.ai", "ollama.com", "huggingface.co", "hf.co"] },
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProxyEntry {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub proxy: Proxy,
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
    pub relay_port: u16,
    pub groups: BTreeMap<String, bool>,
    pub presets: BTreeMap<String, bool>,
    pub extra_domains: Vec<String>,
    pub system_pac: bool,
    pub claude_code: bool,
    pub codex_cli: bool,
    #[serde(rename = "antigravity_settings")]
    pub antigravity: bool,
    pub env_vars: bool,
    pub autostart: bool,
    pub auto_check_min: u32,
    pub notify: bool,
    pub theme: String,
    pub update_url: String,
    pub token: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            proxy: None,
            proxies: vec![],
            active: String::new(),
            failover: true,
            relay_port: 0,
            groups: GROUPS.iter().map(|g| (g.id.to_string(), true)).collect(),
            presets: BTreeMap::new(),
            extra_domains: vec![],
            system_pac: false,
            claude_code: false,
            codex_cli: false,
            antigravity: false,
            env_vars: false,
            autostart: false,
            auto_check_min: 10,
            notify: true,
            theme: "system".into(),
            update_url: String::new(),
            token: String::new(),
        }
    }
}

/// Готовые наборы адресов, которые можно включить галочкой.
pub const PRESETS: &[Group] = &[
    Group { id: "cursor", name: "Cursor", hint: "редактор Cursor", domains: &["cursor.sh", "cursor.com", "cursorapi.com"] },
    Group { id: "perplexity", name: "Perplexity", hint: "поиск с ИИ", domains: &["perplexity.ai", "pplx.ai"] },
    Group { id: "gemini", name: "Gemini", hint: "gemini.google.com и AI Studio", domains: &["gemini.google.com", "aistudio.google.com", "makersuite.google.com", "alkalimakersuite-pa.clients6.google.com"] },
    Group { id: "midjourney", name: "Midjourney", hint: "картинки", domains: &["midjourney.com"] },
    Group { id: "grok", name: "Grok и xAI", hint: "grok.com, x.ai", domains: &["grok.com", "x.ai"] },
    Group { id: "mistral", name: "Mistral", hint: "chat.mistral.ai", domains: &["mistral.ai"] },
    Group { id: "copilot", name: "GitHub Copilot", hint: "подсказки кода", domains: &["githubcopilot.com", "copilot-proxy.githubusercontent.com"] },
    Group { id: "elevenlabs", name: "ElevenLabs", hint: "голос", domains: &["elevenlabs.io"] },
    Group { id: "suno", name: "Suno", hint: "музыка", domains: &["suno.com", "suno.ai"] },
    Group { id: "spotify", name: "Spotify", hint: "музыка", domains: &["spotify.com", "scdn.co", "spotifycdn.com"] },
    Group { id: "notion", name: "Notion AI", hint: "заметки", domains: &["notion.so", "notion.com"] },
];

static LOCK: Mutex<()> = Mutex::new(());

pub fn app_dir() -> PathBuf {
    let base = std::env::var_os("AIROUTE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .unwrap_or_else(|| home_dir().join(".config"));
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
pub fn log_path() -> PathBuf {
    app_dir().join("service.log")
}

impl Config {
    pub fn load() -> Result<Config, String> {
        let _g = LOCK.lock().unwrap();
        match std::fs::read(config_path()) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.to_string()),
            Ok(b) => {
                let mut c: Config = serde_json::from_slice(&b)
                    .map_err(|e| format!("config.json повреждён и не читается — поправьте его или удалите: {e}"))?;
                if c.groups.is_empty() {
                    c.groups = Config::default().groups;
                }
                if let Some(p) = c.proxy.take() {
                    if c.proxies.is_empty() {
                        c.proxies.push(ProxyEntry { id: new_id(), name: "Основной".into(), proxy: p });
                    }
                }
                for e in c.proxies.iter_mut() {
                    e.proxy.pass = crate::platform::unprotect(&e.proxy.pass);
                }
                if !c.proxies.iter().any(|e| e.id == c.active) {
                    c.active = c.proxies.first().map(|e| e.id.clone()).unwrap_or_default();
                }
                Ok(c)
            }
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let _g = LOCK.lock().unwrap();
        let p = config_path();
        let tmp = p.with_extension("json.tmp");
        let mut disk = self.clone();
        for e in disk.proxies.iter_mut() {
            e.proxy.pass = crate::platform::protect(&e.proxy.pass);
        }
        std::fs::write(&tmp, serde_json::to_vec_pretty(&disk).unwrap())
            .map_err(|e| format!("не удалось записать {}: {e}", p.display()))?;
        std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
    }

    pub fn ensure_token(&mut self) {
        if self.token.is_empty() {
            use rand::Rng;
            let b: [u8; 16] = rand::thread_rng().gen();
            self.token = b.iter().map(|x| format!("{x:02x}")).collect();
        }
    }

    /// Итоговый список адресов, которые идут через прокси.
    pub fn domains(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for g in GROUPS {
            if *self.groups.get(g.id).unwrap_or(&false) {
                set.extend(g.domains.iter().map(|d| d.to_string()));
            }
        }
        for g in PRESETS {
            if *self.presets.get(g.id).unwrap_or(&false) {
                set.extend(g.domains.iter().map(|d| d.to_string()));
            }
        }
        set.extend(self.extra_domains.iter().filter_map(|d| normalize_domain(d)));
        set.into_iter().collect()
    }

    pub fn active_proxy(&self) -> Option<&ProxyEntry> {
        self.proxies.iter().find(|e| e.id == self.active).or(self.proxies.first())
    }

    /// Порядок прокси для релея: активный, затем запасные (если включено).
    pub fn upstream_order(&self) -> Vec<ProxyEntry> {
        let mut v: Vec<ProxyEntry> = self.active_proxy().into_iter().cloned().collect();
        if self.failover {
            v.extend(self.proxies.iter().filter(|e| e.id != self.active).cloned());
        }
        v
    }

    pub fn any_feature(&self) -> bool {
        self.system_pac || self.claude_code || self.codex_cli || self.antigravity || self.env_vars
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
    looks_like_host(&d).then_some(d)
}

pub fn relay_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

/// Файл автонастройки: адреса из списка идут в релей, остальное напрямую.
pub fn build_pac(domains: &[String], port: u16) -> String {
    let list = domains.iter().map(|d| format!("{d:?}")).collect::<Vec<_>>().join(", ");
    format!(
        "// AIRoute: адреса программ из списка идут в релей, остальное напрямую.\n\
         // Если релей не отвечает, тоже напрямую.\n\
         var D = [{list}];\n\
         function FindProxyForURL(url, host) {{\n  host = host.toLowerCase();\n  for (var i = 0; i < D.length; i++) {{\n    var d = D[i];\n    if (host === d || dnsDomainIs(host, \".\" + d)) {{\n      return \"PROXY 127.0.0.1:{port}; DIRECT\";\n    }}\n  }}\n  return \"DIRECT\";\n}}\n"
    )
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
        assert!(build_pac(&c.domains(), 1234).contains("PROXY 127.0.0.1:1234; DIRECT"));
    }
    #[test]
    fn go_config_compatible() {
        // config.json от прежней версии на Go читается
        let j = r#"{"proxy":{"scheme":"http","host":"1.2.3.4","port":80,"user":"u","pass":"p"},"relay_port":18765,"groups":{"claude":true},"system_pal":1,"system_pac":true,"antigravity_settings":true,"token":"t"}"#;
        let c: Config = serde_json::from_str(j).unwrap();
        assert!(c.system_pac && c.antigravity && c.relay_port == 18765 && c.proxy.unwrap().user == "u");
    }
}

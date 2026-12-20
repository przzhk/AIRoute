//! Запуск sing-box для прокси vless://: локальный SOCKS на 127.0.0.1.

use crate::config::{app_dir, ProxyEntry};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct SingBox {
    pub bin: Option<PathBuf>,
    children: Mutex<HashMap<String, (Child, u16, String)>>,
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).unwrap_or(18990)
}

impl SingBox {
    pub fn new(bin: Option<PathBuf>) -> Self {
        SingBox { bin, children: Default::default() }
    }

    /// Запускает sing-box для всех vless-прокси и обновляет карту портов.
    pub fn sync(&self, entries: &[ProxyEntry], ports: &Arc<Mutex<HashMap<String, u16>>>) -> Vec<String> {
        let mut errs = vec![];
        let mut ch = self.children.lock().unwrap();
        let wanted: HashMap<&str, &ProxyEntry> = entries.iter().filter(|e| e.proxy.scheme == "vless").map(|e| (e.id.as_str(), e)).collect();
        // остановить лишние и изменённые
        let ids: Vec<String> = ch.keys().cloned().collect();
        for id in ids {
            let keep = wanted.get(id.as_str()).is_some_and(|e| ch.get(&id).is_some_and(|c| c.2 == e.proxy.pass));
            let dead = ch.get_mut(&id).is_some_and(|c| c.0.try_wait().ok().flatten().is_some());
            if !keep || dead {
                if let Some(mut c) = ch.remove(&id) {
                    let _ = c.0.kill();
                }
                ports.lock().unwrap().remove(&id);
            }
        }
        for (id, e) in wanted {
            if ch.contains_key(id) {
                continue;
            }
            let Some(bin) = &self.bin else {
                errs.push("sing-box не найден рядом с программой".into());
                continue;
            };
            let v = match crate::vless::parse_vless(&e.proxy.pass) {
                Ok(v) => v,
                Err(err) => {
                    errs.push(err);
                    continue;
                }
            };
            let port = free_port();
            let dir = app_dir().join("sing-box");
            let _ = std::fs::create_dir_all(&dir);
            let cfgp = dir.join(format!("{id}.json"));
            if let Err(err) = std::fs::write(&cfgp, serde_json::to_vec_pretty(&v.singbox_config(port)).unwrap()) {
                errs.push(err.to_string());
                continue;
            }
            let log = std::fs::File::create(dir.join(format!("{id}.log"))).ok();
            let mut cmd = Command::new(bin);
            cmd.args(["run", "-c"]).arg(&cfgp).stdin(Stdio::null()).stdout(Stdio::null());
            match log {
                Some(f) => cmd.stderr(f),
                None => cmd.stderr(Stdio::null()),
            };
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            match cmd.spawn() {
                Ok(c) => {
                    ch.insert(id.to_string(), (c, port, e.proxy.pass.clone()));
                    ports.lock().unwrap().insert(id.to_string(), port);
                }
                Err(err) => errs.push(format!("sing-box не запустился: {err}")),
            }
        }
        errs
    }

    pub fn stop_all(&self) {
        for (_, (mut c, _, _)) in self.children.lock().unwrap().drain() {
            let _ = c.kill();
        }
    }
}

impl Drop for SingBox {
    fn drop(&mut self) {
        self.stop_all();
    }
}

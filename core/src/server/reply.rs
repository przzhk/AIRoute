//! Что отвечает серверный сценарий и что из этого следует. Без сети: только разбор, решения и тексты.
//! Всё пришедшее с сервера считается чужим: берутся только строки «AR:ключ=значение» и только ожидаемого вида.

use super::Fail;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;

/// Порты прокси по порядку выбора.
const PORTS: [u16; 2] = [443, 8443];
/// Меньше этого systemd не перечитывает службы; MemTotal у машины «256 МБ» около 220.
const MIN_MEM_SYSTEMD: u32 = 200;
const MIN_MEM_OPENRC: u32 = 90;
const MIN_DISK: u32 = 150;

pub(super) struct Reply(Vec<(String, String)>);

impl Reply {
    pub(super) fn parse<'a>(lines: impl IntoIterator<Item = &'a str>) -> Reply {
        let pair = |line: &str| {
            let (key, value) = line.strip_prefix("AR:")?.split_once('=')?;
            let value = value.trim();
            (value.len() <= 4096 && !value.chars().any(char::is_control)).then(|| (key.to_string(), value.to_string()))
        };
        Reply(lines.into_iter().filter_map(pair).collect())
    }

    fn all<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> {
        self.0.iter().filter(move |p| p.0 == key).map(|p| p.1.as_str())
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().find(|p| p.0 == key).map(|p| p.1.as_str())
    }

    /// Ответы служб о стране; пустой ответ — служба промолчала.
    pub(super) fn countries(&self) -> impl Iterator<Item = &str> {
        self.all("country")
    }

    /// Чем сценарий объяснил неудачу. `port` нужен тексту о занятом порте.
    pub(super) fn error(&self, port: u16) -> Option<Fail> {
        Some(match self.get("error")? {
            "need_root" => Fail::NoAdmin,
            "no_init" => Fail::NoInit,
            "busy" => Fail::Busy,
            "dir_taken" | "service_taken" | "user_taken" | "not_ours" => Fail::DirTaken,
            "port_busy" => Fail::PortTaken(port),
            "read_only" => Fail::ReadOnly,
            "no_space" => Fail::NoSpace,
            "download" => Fail::Download,
            "checksum" | "unpack" => Fail::Checksum,
            "not_installed" => Fail::NotInstalled,
            "remove" => Fail::RemoveFailed,
            "firewall" => Fail::Firewall,
            "binary" => Fail::Unsupported,
            "broken" => Fail::Broken,
            // user, keys, config, service, not_listening и всё, чего мы не знаем
            _ => Fail::Service,
        })
    }

    pub(super) fn done(&self) -> bool {
        self.get("done") == Some("1")
    }

    pub(super) fn already(&self) -> bool {
        self.get("already") == Some("1")
    }

    pub(super) fn removed(&self) -> bool {
        self.get("removed") == Some("1")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Installed {
    No,
    Partial,
    Complete(u16),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Facts {
    /// «Debian 12».
    pub system: String,
    /// «amd64» или «arm64»; для других сборки нет.
    pub arch: Option<&'static str>,
    /// «systemd» или «openrc»; пусто — ни того, ни другого.
    pub init: String,
    pub mem_mb: u32,
    pub disk_mb: u32,
    pub read_only: bool,
    /// Свой набор правил, который сценарий не переписывает: порт открывают вручную.
    pub manual_firewall: bool,
    /// Нет одной из программ, без которых сценарий не работает.
    pub missing_tool: bool,
    /// Идёт прошлая установка или уборка.
    pub running: bool,
    /// Наши имена заняты не нами.
    pub foreign: bool,
    pub installed: Installed,
    /// Кто занял 443 и 8443; пустое имя — занят, но неизвестно кем.
    pub busy: [Option<String>; 2],
}

fn system_name(id: &str, version: &str) -> String {
    let name = match id {
        "debian" => "Debian",
        "ubuntu" => "Ubuntu",
        "alpine" => "Alpine",
        "almalinux" => "AlmaLinux",
        "rocky" => "Rocky Linux",
        "centos" => "CentOS",
        "fedora" => "Fedora",
        "arch" => "Arch Linux",
        _ => "Linux",
    };
    // у Alpine в версии три числа, человеку хватает двух
    let version: Vec<&str> = version.split('.').take(2).collect();
    let version: String = version.join(".").chars().filter(|c| c.is_ascii_digit() || *c == '.').take(8).collect();
    format!("{name} {version}").trim_end().to_string()
}

/// Имя чужой программы с сервера: только то, из чего бывают имена программ.
fn program_name(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c)).take(32).collect()
}

pub(super) fn facts(reply: &Reply) -> Result<Facts, Fail> {
    if reply.get("end") != Some("1") {
        return Err(Fail::Garbled);
    }
    let text = |key| reply.get(key).unwrap_or("");
    let number = |key| text(key).parse::<u32>().unwrap_or(0);
    let installed = match text("installed") {
        "complete" => Installed::Complete(text("installed_port").parse().ok().filter(|p| *p != 0).ok_or(Fail::Garbled)?),
        "partial" => Installed::Partial,
        _ => Installed::No,
    };
    let init = match text("init") {
        i @ ("systemd" | "openrc") => i,
        _ => "",
    };
    Ok(Facts {
        system: system_name(text("os"), text("os_ver")),
        arch: match text("arch") {
            "amd64" => Some("amd64"),
            "arm64" => Some("arm64"),
            _ => None,
        },
        init: init.into(),
        mem_mb: number("mem_mb"),
        disk_mb: number("disk_mb"),
        read_only: text("read_only") == "1",
        manual_firewall: text("firewall") == "nftables" || (text("firewall") == "iptables" && init != "systemd"),
        missing_tool: reply.get("missing").is_some(),
        running: text("running") == "1",
        foreign: reply.get("foreign").is_some(),
        installed,
        busy: ["busy443", "busy8443"].map(|key| reply.get(key).map(program_name)),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Decision {
    pub port: u16,
    pub installed: bool,
    pub notes: Vec<String>,
}

/// Можно ли ставить и на какой порт.
pub(super) fn decide(f: &Facts) -> Result<Decision, Fail> {
    if f.running {
        return Err(Fail::Busy);
    }
    if f.missing_tool || f.arch.is_none() {
        return Err(Fail::Unsupported);
    }
    if f.init.is_empty() {
        return Err(Fail::NoInit);
    }
    let mut notes = vec![];
    if let Installed::Complete(port) = f.installed {
        return Ok(Decision { port, installed: true, notes });
    }
    if f.foreign {
        return Err(Fail::DirTaken);
    }
    if f.mem_mb < if f.init == "systemd" { MIN_MEM_SYSTEMD } else { MIN_MEM_OPENRC } {
        return Err(Fail::LowMemory);
    }
    if f.read_only {
        return Err(Fail::ReadOnly);
    }
    if f.disk_mb < MIN_DISK {
        return Err(Fail::NoSpace);
    }
    let partial = f.installed == Installed::Partial;
    // остаток нашей прерванной установки порт не занимает: установка уберёт его первой
    let free = |i: usize| f.busy[i].as_deref().is_none_or(|owner| partial && owner == "sing-box");
    let who = |i: usize| match f.busy[i].as_deref() {
        Some("") | None => "другой программой".to_string(),
        Some(name) => format!("программой {name}"),
    };
    let port = match PORTS.iter().enumerate().find(|(i, _)| free(*i)) {
        Some((0, &port)) => port,
        Some((_, &port)) => {
            notes.push(format!("Порт 443 занят {}. Её не трогаем, прокси будет на порту {port}.", who(0)));
            port
        }
        None => return Err(Fail::PortsBusy),
    };
    if partial {
        notes.push("Прошлая установка не закончилась: программа уберёт остатки и поставит заново.".into());
    }
    if f.manual_firewall {
        notes.push(format!("На сервере свои правила брандмауэра, программа их не меняет. Откройте в них порт {port} (TCP и UDP)."));
    }
    Ok(Decision { port, installed: false, notes })
}

/// Параметры установленного прокси, из которых собираются ссылки.
#[derive(Clone, PartialEq)]
pub(super) struct Client {
    pub uuid: String,
    pub pbk: String,
    pub sid: String,
    pub port: u16,
    pub hy_password: String,
    pub obfs: String,
    /// Сертификат Hysteria2 (DER).
    pub cert: Vec<u8>,
}

pub(super) fn client(reply: &Reply) -> Result<Client, Fail> {
    let value = |key: &str, lengths: std::ops::RangeInclusive<usize>, allowed: &str| {
        let v = reply.get(key).ok_or(Fail::Garbled)?;
        let fits = lengths.contains(&v.len()) && v.chars().all(|c| c.is_ascii_alphanumeric() || allowed.contains(c));
        if fits { Ok(v.to_string()) } else { Err(Fail::Garbled) }
    };
    Ok(Client {
        uuid: value("uuid", 36..=36, "-")?,
        pbk: value("pbk", 40..=48, "-_")?,
        sid: value("sid", 2..=16, "")?,
        port: value("port", 1..=5, "")?.parse().ok().filter(|p| *p != 0).ok_or(Fail::Garbled)?,
        hy_password: value("hy_password", 16..=64, "")?,
        obfs: value("obfs", 16..=64, "")?,
        cert: STANDARD.decode(value("cert", 100..=4096, "+/=")?).map_err(|_| Fail::Garbled)?,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn reply(lines: &str) -> Reply {
        Reply::parse(lines.lines())
    }

    const CLEAN: &str = "AR:os=debian\nAR:os_ver=12\nAR:arch=amd64\nAR:init=systemd\nAR:mem_mb=960\nAR:disk_mb=8000\nAR:firewall=none\nAR:end=1";

    fn facts_with(extra: &str) -> Facts {
        // первое значение ключа главнее: добавки идут раньше образца
        facts(&reply(&format!("{extra}\n{CLEAN}"))).unwrap()
    }

    #[test]
    fn only_marked_lines_count_and_control_characters_drop_the_line() {
        let r = reply("Welcome!\nAR:os=debian\n AR:arch=x\nAR:os_ver=12\u{1b}[31m\nAR:broken\nAR:init= openrc ");
        assert_eq!((r.get("os"), r.get("arch"), r.get("os_ver"), r.get("init")), (Some("debian"), None, None, Some("openrc")));
        let long = format!("AR:os={}", "a".repeat(5000));
        assert!(reply(&long).get("os").is_none());
    }

    #[test]
    fn clean_server_gets_443_without_notes() {
        let f = facts_with("");
        assert_eq!(f.system, "Debian 12");
        assert_eq!(decide(&f), Ok(Decision { port: 443, installed: false, notes: vec![] }));
    }

    #[test]
    fn an_answer_cut_short_is_not_trusted() {
        assert_eq!(facts(&reply(CLEAN.strip_suffix("AR:end=1").unwrap())), Err(Fail::Garbled));
        assert_eq!(facts(&reply(&format!("AR:installed=complete\n{CLEAN}"))), Err(Fail::Garbled));
    }

    #[test]
    fn busy_ports() {
        let notes = |extra: &str| decide(&facts_with(extra)).map(|d| (d.port, d.notes));
        assert_eq!(notes("AR:busy443=nginx").unwrap(), (8443, vec!["Порт 443 занят программой nginx. Её не трогаем, прокси будет на порту 8443.".to_string()]));
        assert_eq!(notes("AR:busy443=").unwrap().1[0], "Порт 443 занят другой программой. Её не трогаем, прокси будет на порту 8443.");
        assert_eq!(notes("AR:busy8443=x"), Ok((443, vec![])));
        assert_eq!(notes("AR:busy443=a\nAR:busy8443=b"), Err(Fail::PortsBusy));
        // имя чужой программы в окно попадает без знаков разметки
        assert!(notes("AR:busy443=<img src=x>").unwrap().1[0].contains("программой imgsrcx."));
    }

    #[test]
    fn leftover_of_our_install_does_not_occupy_the_port() {
        let d = decide(&facts_with("AR:installed=partial\nAR:busy443=sing-box")).unwrap();
        assert_eq!((d.port, d.installed, d.notes.len()), (443, false, 1));
        // чужой sing-box без нашей метки порт занимает
        assert_eq!(decide(&facts_with("AR:busy443=sing-box")).unwrap().port, 8443);
    }

    #[test]
    fn a_complete_install_keeps_its_port_whatever_else_is_tight() {
        let f = facts_with("AR:installed=complete\nAR:installed_port=8443\nAR:busy8443=sing-box\nAR:disk_mb=10\nAR:foreign=airoute");
        assert_eq!(decide(&f), Ok(Decision { port: 8443, installed: true, notes: vec![] }));
    }

    #[test]
    fn refusals() {
        for (extra, want) in [
            ("AR:running=1", Fail::Busy),
            ("AR:arch=other", Fail::Unsupported),
            ("AR:missing=flock", Fail::Unsupported),
            ("AR:init=none", Fail::NoInit),
            ("AR:foreign=/opt/airoute", Fail::DirTaken),
            ("AR:mem_mb=180", Fail::LowMemory),
            ("AR:read_only=1", Fail::ReadOnly),
            ("AR:disk_mb=149", Fail::NoSpace),
        ] {
            assert_eq!(decide(&facts_with(extra)), Err(want), "{extra}");
        }
        assert!(decide(&facts_with("AR:init=openrc\nAR:mem_mb=100")).is_ok());
    }

    #[test]
    fn a_firewall_we_do_not_edit_is_named() {
        for (extra, manual) in [
            ("AR:firewall=nftables", true),
            ("AR:firewall=iptables", false),
            ("AR:firewall=iptables\nAR:init=openrc", true),
            ("AR:firewall=ufw", false),
        ] {
            assert_eq!(!decide(&facts_with(extra)).unwrap().notes.is_empty(), manual, "{extra}");
        }
    }

    #[test]
    fn systems_are_named_for_people() {
        assert_eq!(system_name("alpine", "3.25.1"), "Alpine 3.25");
        assert_eq!(system_name("ubuntu", "24.04"), "Ubuntu 24.04");
        assert_eq!(system_name("arch", ""), "Arch Linux");
        assert_eq!(system_name("evil\n", "<b>1"), "Linux 1");
    }

    pub(in crate::server) fn client_lines(cert: &str) -> String {
        format!(
            "AR:uuid=bf000d23-0752-40b4-affe-68f7707a9661\nAR:pbk={}\nAR:sid=0123456789abcdef\nAR:port=443\n\
             AR:hy_password={}\nAR:obfs={}\nAR:cert={cert}",
            "A".repeat(43),
            "a".repeat(32),
            "b".repeat(32)
        )
    }

    #[test]
    fn client_parameters_are_checked_one_by_one() {
        let good = client_lines(&STANDARD.encode([7u8; 300]));
        let c = client(&reply(&good)).unwrap();
        assert_eq!((c.port, c.cert.len()), (443, 300));
        for (from, to) in [
            ("AR:uuid=bf", "AR:uuid=b\""),
            ("AR:port=443", "AR:port=0"),
            ("AR:port=443", "AR:port=70000"),
            ("AR:sid=0123456789abcdef", "AR:sid=x&y=1"),
            ("AR:hy_password=a", "AR:hy_password=@"),
            ("AR:obfs=", "AR:other="),
        ] {
            assert!(client(&reply(&good.replacen(from, to, 1))).is_err(), "{to}");
        }
    }

    #[test]
    fn script_errors_become_texts() {
        for (code, want) in [("port_busy", Fail::PortTaken(443)), ("checksum", Fail::Checksum), ("not_listening", Fail::Service), ("???", Fail::Service)] {
            assert_eq!(reply(&format!("AR:error={code}")).error(443), Some(want), "{code}");
        }
        assert_eq!(reply("AR:done=1").error(443), None);
    }
}

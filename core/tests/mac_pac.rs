//! Чистые части macOS: прокси, сеть и сон, однократный запуск. Сама система не трогается.
#![cfg(target_os = "macos")]

use airoute_core::{owned, platform};

#[path = "../src/platform/mac/pac_logic.rs"]
mod pac;
#[path = "../src/platform/mac/net_logic.rs"]
mod net;
#[path = "../src/platform/mac/plist.rs"]
mod plist;

use owned::Ledger;
use pac::{Announced, Net, Proxy, Service};
use std::cell::RefCell;
use std::collections::BTreeMap;

const PORT: u16 = 8877;

#[test]
fn a_vpn_proxy_on_top_is_seen_in_the_effective_settings() {
    let ours = "http://127.0.0.1:8877/proxy.pac?v=5";
    let scoped = format!("  __SCOPED__ : <dictionary> {{\n    en0 : <dictionary> {{\n      ProxyAutoConfigEnable : 1\n      ProxyAutoConfigURLString : {ours}\n    }}\n  }}\n");
    let plain = format!("<dictionary> {{\n  ExceptionsList : <array> {{\n    0 : *.local\n  }}\n  ProxyAutoConfigEnable : 1\n  ProxyAutoConfigURLString : {ours}\n}}\n");
    let vpn = format!("<dictionary> {{\n  HTTPEnable : 0\n{scoped}}}\n");
    assert_eq!(pac::effective_pac(&plain), Proxy { enabled: true, url: ours.into() });
    assert!(!pac::overridden(true, &pac::effective_pac(&plain), PORT));
    assert!(pac::overridden(true, &pac::effective_pac(&vpn), PORT));
    assert!(!pac::overridden(false, &pac::effective_pac(&vpn), PORT));
}

/// networksetup в памяти. Как настоящий: адрес не стирается.
#[derive(Default)]
struct Fake {
    services: RefCell<Vec<Service>>,
    state: RefCell<BTreeMap<String, Proxy>>,
    refuse: RefCell<Vec<String>>,
    list_fails: std::cell::Cell<bool>,
}

impl Fake {
    fn new(names: &[&str]) -> Fake {
        let f = Fake::default();
        names.iter().for_each(|n| f.add(n));
        f
    }
    fn add(&self, name: &str) {
        self.services.borrow_mut().push(Service { name: name.into(), enabled: true });
    }
    fn get(&self, name: &str) -> Proxy {
        self.state.borrow().get(name).cloned().unwrap_or_default()
    }
    fn put(&self, name: &str, enabled: bool, url: &str) {
        self.state.borrow_mut().insert(name.into(), Proxy { enabled, url: url.into() });
    }
}

impl Net for Fake {
    fn services(&self) -> Result<Vec<Service>, String> {
        match self.list_fails.get() {
            true => Err("нет списка".into()),
            false => Ok(self.services.borrow().clone()),
        }
    }
    fn query(&self, s: &str) -> Result<Proxy, String> {
        Ok(self.get(s))
    }
    fn set(&self, s: &str, p: &Proxy) -> Result<(), String> {
        if self.refuse.borrow().iter().any(|r| r == s) {
            return Err("отказ".into());
        }
        let url = if p.url.is_empty() { self.get(s).url } else { p.url.clone() };
        self.put(s, p.enabled, &url);
        Ok(())
    }
}

fn ledger() -> (tempfile::TempDir, Ledger) {
    let dir = tempfile::tempdir().unwrap();
    let l = Ledger::at(dir.path().join("owned.json"));
    (dir, l)
}

fn set(f: &Fake, l: &Ledger, on: bool, a: &mut Option<Announced>, now: i64) -> Result<(), String> {
    pac::set_pac(f, l, on, PORT, "body", a, now)
}

#[test]
fn parses_networksetup_output() {
    let services = pac::parse_services("An asterisk (*) denotes that a network service is disabled.\nWi-Fi\n*Thunderbolt Bridge\nINCY\n");
    assert_eq!(services.iter().map(|s| (s.name.as_str(), s.enabled)).collect::<Vec<_>>(), [("Wi-Fi", true), ("Thunderbolt Bridge", false), ("INCY", true)]);
    assert_eq!(pac::parse_autoproxy("URL: (null)\nEnabled: No\n").unwrap(), Proxy::default());
    assert_eq!(pac::parse_autoproxy("URL: http://a/p.pac\nEnabled: Yes\n").unwrap(), Proxy { enabled: true, url: "http://a/p.pac".into() });
    assert!(pac::parse_autoproxy("что-то другое").is_err());
    assert!(pac::failure(true, "", "").is_none());
    assert!(pac::failure(true, "** Error: The parameters were not valid.", "").is_some());
    assert!(pac::failure(false, "** Error: Command requires admin privileges.", "").unwrap().contains("администратора"));
}

#[test]
fn builds_commands() {
    let on = Proxy { enabled: true, url: "u".into() };
    assert_eq!(pac::set_args("Wi-Fi", &on), vec![vec!["-setautoproxyurl", "Wi-Fi", "u"], vec!["-setautoproxystate", "Wi-Fi", "on"]]);
    assert_eq!(pac::set_args("Wi-Fi", &Proxy::default()), vec![vec!["-setautoproxystate", "Wi-Fi", "off"]]);
    assert_eq!(pac::get_args("A B"), ["-getautoproxyurl", "A B"]);
    assert_eq!(pac::list_args(), ["-listallnetworkservices"]);
}

#[test]
fn our_disabled_url_reads_as_empty() {
    let off = |url: &str| pac::normal(Proxy { enabled: false, url: url.into() });
    assert_eq!(off(&pac::versioned_url(PORT, 5)), Proxy::default());
    assert_eq!(off(&pac::versioned_url(1, 5)), Proxy::default());
    assert_eq!(off("http://127.0.0.1:1/proxy.pac").url, "http://127.0.0.1:1/proxy.pac");
    assert_eq!(off("http://corp/proxy.pac").url, "http://corp/proxy.pac");
    assert!(!pac::matches_pac("http://127.0.0.1:88770/proxy.pac?v=1", PORT));
}

#[test]
fn enable_then_disable_restores_every_service() {
    let (f, (_dir, l)) = (Fake::new(&["Wi-Fi", "Lan", "Old"]), ledger());
    f.put("Lan", false, "http://corp/a.pac");
    f.put("Old", true, "http://corp/b.pac");
    let mut a = None;
    set(&f, &l, true, &mut a, 100).unwrap();
    assert_eq!(pac::coverage(&f, PORT), (true, true));
    assert_eq!(f.get("Wi-Fi"), Proxy { enabled: true, url: pac::versioned_url(PORT, 100) });
    assert!(!pac::displaced(&f, &l));
    // повторное применение не меняет адрес, новое тело — меняет
    set(&f, &l, true, &mut a, 200).unwrap();
    assert_eq!(f.get("Wi-Fi").url, pac::versioned_url(PORT, 100));
    pac::set_pac(&f, &l, true, PORT, "other", &mut a, 50).unwrap();
    assert_eq!(f.get("Wi-Fi").url, pac::versioned_url(PORT, 101));
    set(&f, &l, false, &mut a, 300).unwrap();
    assert_eq!(pac::coverage(&f, PORT), (false, false));
    assert!(!f.get("Wi-Fi").enabled);
    assert_eq!(f.get("Lan"), Proxy { enabled: false, url: "http://corp/a.pac".into() });
    assert_eq!(f.get("Old"), Proxy { enabled: true, url: "http://corp/b.pac".into() });
    assert!(l.entries().unwrap().is_empty());
}

#[test]
fn user_changes_are_kept() {
    let (f, (_dir, l)) = (Fake::new(&["Wi-Fi", "Lan"]), ledger());
    let mut a = None;
    set(&f, &l, true, &mut a, 1).unwrap();
    f.put("Wi-Fi", true, "http://mine/a.pac");
    f.put("Lan", false, &pac::versioned_url(PORT, 1));
    assert!(pac::displaced(&f, &l));
    set(&f, &l, false, &mut a, 2).unwrap();
    assert_eq!(f.get("Wi-Fi").url, "http://mine/a.pac");
    assert!(f.get("Wi-Fi").enabled && !f.get("Lan").enabled);
}

#[test]
fn one_refusal_does_not_stop_others() {
    let (f, (_dir, l)) = (Fake::new(&["VPN", "Wi-Fi"]), ledger());
    f.refuse.borrow_mut().push("VPN".into());
    let err = set(&f, &l, true, &mut None, 1).unwrap_err();
    assert!(err.contains("VPN") && !err.contains("Wi-Fi"), "{err}");
    assert_eq!(pac::coverage(&f, PORT), (false, true));
    set(&f, &l, false, &mut None, 2).unwrap();
    assert!(!f.get("Wi-Fi").enabled);
}

#[test]
fn new_vanished_and_disabled_services() {
    let (f, (_dir, l)) = (Fake::new(&["Wi-Fi", "Usb"]), ledger());
    let mut a = None;
    set(&f, &l, true, &mut a, 7).unwrap();
    f.put("Wi-Fi", false, "");
    f.add("Phone");
    assert!(pac::pick_up(&f, &l, PORT, 7).unwrap());
    assert_eq!(f.get("Phone").url, pac::versioned_url(PORT, 7));
    assert!(!f.get("Wi-Fi").enabled, "снятое не возвращается");
    assert!(!pac::pick_up(&f, &l, PORT, 7).unwrap());
    // сбой списка ничего не забывает
    f.list_fails.set(true);
    assert!(set(&f, &l, true, &mut a, 8).is_err());
    assert_eq!(l.entries().unwrap().len(), 3);
    f.list_fails.set(false);
    f.services.borrow_mut().retain(|s| s.name != "Usb");
    f.services.borrow_mut()[0].enabled = false;
    set(&f, &l, false, &mut a, 9).unwrap();
    assert!(l.entries().unwrap().is_empty(), "выключенной вернули, исчезнувшую забыли");
    assert!(!f.get("Phone").enabled);
}

#[test]
fn lost_ledger_is_adopted() {
    let (f, (_dir, l)) = (Fake::new(&["Wi-Fi"]), ledger());
    f.put("Wi-Fi", true, &pac::versioned_url(PORT, 3));
    set(&f, &l, false, &mut None, 4).unwrap();
    assert!(!f.get("Wi-Fi").enabled);
}

#[test]
fn network_snapshot_ignores_local_addresses() {
    let a = |i: &str, ip: &str| (i.to_string(), ip.to_string());
    let (seen, up) = net::snapshot(&[], &[a("lo0", "127.0.0.1"), a("en0", "fe80::1%en0"), a("en0", "169.254.1.1")]);
    assert!(seen.is_empty() && !up);
    let primary = [("IPv4", "en0".to_string(), "10.0.0.1".to_string())];
    let (seen, up) = net::snapshot(&primary, &[a("en0", "10.0.0.2"), a("en0", "10.0.0.2")]);
    assert_eq!(seen, ["address en0 10.0.0.2", "route IPv4 en0 10.0.0.1"]);
    assert!(up);
    let last = std::sync::Mutex::new(seen.clone());
    net::changed_in(&last, || (seen.clone(), true), |_| panic!("перемены не было"));
    let mut told = false;
    net::changed_in(&last, || (vec![], false), |up| told = !up);
    assert!(told);
}

#[test]
fn power_messages() {
    use platform::Signal;
    assert_eq!(net::power_action(0xe0000270), (None, true));
    assert_eq!(net::power_action(0xe0000280), (Some(Signal::Suspend), true));
    assert_eq!(net::power_action(0xe0000300), (Some(Signal::Resume), false));
    assert_eq!(net::power_action(0), (None, false));
}

#[test]
fn run_once_plist() {
    assert_eq!(plist::arguments("/x/airoute"), ["/x/airoute", "--hidden"]);
    let inside = plist::arguments("/Applications/A&B.app/Contents/MacOS/airoute-backend");
    assert_eq!(inside, ["/usr/bin/open", "-g", "/Applications/A&B.app", "--args", "--hidden"]);
    let text = plist::plist(&inside);
    assert!(text.contains("<string>/Applications/A&amp;B.app</string>"));
    assert!(text.contains("<key>RunAtLoad</key>"));
    assert_eq!(plist::path(std::path::Path::new("/h")), std::path::Path::new("/h/Library/LaunchAgents/app.airoute.recover.plist"));
}

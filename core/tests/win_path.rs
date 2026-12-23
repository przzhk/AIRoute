//! PATH для обёртки codex: меняется только наша папка. Чистые функции, реестр не трогается.

use airoute_core::integrations::path_with;
use std::path::Path;

#[cfg(windows)]
const OURS: &str = r"C:\Users\u\.codex-proxy\bin";

#[cfg(windows)]
#[test]
fn only_our_folder_is_added_or_removed() {
    let ours = Path::new(OURS);
    let other = r"C:\Tools;;%SystemRoot%\x;D:\B\;";
    let on = path_with(other, ours, true);
    assert_eq!(on, format!("{OURS};{other}"));
    assert_eq!(path_with(&on, ours, false), other, "пустые записи, %VAR% и хвостовая ; на месте");
    assert_eq!(path_with(&on, ours, true), on);
    // регистр и обратная черта в конце не важны; повтор убирается, папка переезжает в начало
    let twice = format!(r"C:\a;{}\;C:\b;{OURS}", OURS.to_uppercase());
    assert_eq!(path_with(&twice, ours, true), format!(r"{OURS};C:\a;C:\b"));
    assert_eq!(path_with(&twice, ours, false), r"C:\a;C:\b");
    assert_eq!(path_with(OURS, ours, false), "");
    assert_eq!(path_with("", ours, true), OURS);
    assert_eq!(path_with("", ours, false), "");
}

#[cfg(windows)]
#[test]
fn variables_in_path_entries_are_recognised() {
    let dir = format!(r"{}\codex-bin", std::env::var("SystemRoot").unwrap());
    assert_eq!(path_with(r"%SystemRoot%\codex-bin;C:\a", Path::new(&dir), false), r"C:\a");
}

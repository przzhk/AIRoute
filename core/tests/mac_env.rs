//! Чистые части macOS: переменные окружения и шифрование. Ни launchd, ни Связка ключей не трогаются.
#![cfg(target_os = "macos")]

#[path = "../src/platform/mac/env_logic.rs"]
mod env;
#[path = "../src/platform/mac/seal.rs"]
mod seal;

#[test]
fn launchctl_commands() {
    assert_eq!(env::set_args("A", Some("v w")), ["setenv", "A", "v w"]);
    assert_eq!(env::set_args("A", None), ["unsetenv", "A"]);
    assert_eq!(env::set_args("A", Some("")), ["unsetenv", "A"]);
    assert_eq!(env::get_args("A"), ["getenv", "A"]);
    assert_eq!(env::parse_getenv("x\n"), Some("x".into()));
    assert_eq!(env::parse_getenv("\n"), None);
    assert_eq!(env::parse_getenv(""), None);
    assert!(env::check_name("HTTPS_PROXY").is_ok());
    assert!(env::check_name("A=B").is_err() && env::check_name("").is_err());
}

#[test]
fn path_block_leaves_the_rest_alone() {
    let user = "eval \"$(brew shellenv)\"\n";
    assert_eq!(env::read_path(user).unwrap(), "");
    assert_eq!(env::write_path(user, "").unwrap(), user);
    let value = r#"/a b:/q"$x`y\z"#;
    let with = env::write_path(user, value).unwrap();
    assert!(with.starts_with(user));
    assert_eq!(env::read_path(&with).unwrap(), value);
    let with = env::write_path(&format!("{with}alias x=y\n"), "/new").unwrap();
    assert_eq!(env::read_path(&with).unwrap(), "/new");
    assert_eq!(env::write_path(&with, "").unwrap(), format!("{user}alias x=y\n"));
    assert!(env::write_path("x", "/a").unwrap().starts_with("x\n# >>>"));
    assert!(env::write_path(user, "a\nb").is_err());
    assert!(env::write_path("# >>> AIRoute PATH >>>\nexport X=1\n", "/a").is_err());
}

#[test]
fn system_paths() {
    let files = ["/usr/bin\n/bin\n".to_string(), "/opt/x\n\n/bin\n".to_string()];
    assert_eq!(env::join_paths(&files), "/usr/bin:/bin:/opt/x");
}

#[test]
fn sealing() {
    let (key, other) = (seal::new_key().unwrap(), seal::new_key().unwrap());
    let sealed = seal::seal("dpapi:", &key, "пароль").unwrap();
    assert!(sealed.starts_with("dpapi:") && !sealed.contains("пароль"));
    assert_ne!(sealed, seal::seal("dpapi:", &key, "пароль").unwrap());
    assert_eq!(seal::open("dpapi:", &key, &sealed).as_deref(), Some("пароль"));
    assert_eq!(seal::open("dpapi:", &other, &sealed), None);
    assert_eq!(seal::open("dpapi:", &key, "dpapi:AQAAANCM"), None);
    assert_eq!(seal::open("dpapi:", &key, "dpapi:!"), None);
}

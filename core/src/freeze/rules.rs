//! Кого можно замораживать: правила как данные и чистые функции над списком процессов. Windows здесь не спрашивают.
//!
//! Процесс опознаётся по полному пути exe (у программ под node.exe — по пути скрипта), а не по имени или номеру.
//! Всё, что не подошло под правило, остаётся работать.

use crate::link::FrozenView;
use airoute_contract::AppId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Программы, ради которых замораживают, и то, что трогать нельзя.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    pub products: Vec<Product>,
    /// Файлы и папки, которые не трогаются ни при каком правиле: сама AIRoute и sing-box.
    #[serde(default)]
    pub keep: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Product {
    /// Как в окне: "claude" | "chatgpt" | "antigravity" | "cursor".
    pub id: String,
    pub name: String,
    /// Программа для терминала: если заморожена и программа с окном, называется по той.
    #[serde(default)]
    pub cli: bool,
    /// Маски полного пути exe: `*` — любые знаки внутри одного имени, `**` — любое число папок.
    pub images: Vec<String>,
    /// Маски пути скрипта, который выполняет node.exe.
    #[serde(default)]
    pub scripts: Vec<String>,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.products.iter().all(|p| p.images.is_empty() && p.scripts.is_empty())
    }
}

/// Никогда не замораживаются, где бы ни лежали: оболочки, терминалы, браузеры, редакторы, в которых программа для
/// терминала только гостит, части Windows и сама AIRoute.
const NEVER: &[&str] = &[
    "cmd.exe", "powershell.exe", "pwsh.exe", "bash.exe", "sh.exe", "zsh.exe", "fish.exe", "nu.exe", "busybox.exe", "wsl.exe", "wslhost.exe",
    "windowsterminal.exe", "wt.exe", "openconsole.exe", "conhost.exe", "conemu.exe", "conemu64.exe", "conemuc.exe", "conemuc64.exe",
    "mintty.exe", "alacritty.exe", "wezterm.exe", "wezterm-gui.exe", "winpty-agent.exe", "hyper.exe", "tabby.exe",
    "chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "browser.exe", "iexplore.exe", "chromium.exe", "arc.exe",
    "code.exe", "code - insiders.exe", "devenv.exe", "idea64.exe", "pycharm64.exe", "webstorm64.exe", "windsurf.exe", "zed.exe", "sublime_text.exe",
    "explorer.exe", "svchost.exe", "csrss.exe", "winlogon.exe", "services.exe", "lsass.exe", "smss.exe", "wininit.exe", "dwm.exe",
    "taskmgr.exe", "sihost.exe", "ctfmon.exe", "runtimebroker.exe",
    "airoute.exe", "airoute-guard.exe", "sing-box.exe",
];

/// То же в macOS. Имена без `.exe`: на пути Windows они не влияют (там путь начинается с диска).
const NEVER_UNIX: &[&str] = &[
    "zsh", "bash", "sh", "fish", "dash", "csh", "tcsh", "ksh", "nu", "pwsh", "tmux", "screen", "login", "sshd", "launchd",
    "terminal", "iterm2", "ghostty", "kitty", "wezterm", "wezterm-gui", "alacritty", "warp", "hyper", "tabby",
    "code", "airoute", "airoute-guard", "airoute-backend", "sing-box",
];

/// Программы, всё содержимое которых не замораживается: терминалы, браузеры, редакторы, AIRoute.
const NEVER_BUNDLES: &[&str] = &[
    "terminal.app", "iterm.app", "ghostty.app", "kitty.app", "wezterm.app", "alacritty.app", "warp.app", "hyper.app", "tabby.app",
    "safari.app", "google chrome.app", "chromium.app", "firefox.app", "microsoft edge.app", "brave browser.app", "opera.app",
    "vivaldi.app", "arc.app", "visual studio code.app", "visual studio code - insiders.app", "xcode.app", "zed.app", "windsurf.app",
    "sublime text.app", "finder.app", "airoute.app",
];

/// Корень путей macOS в приведённом виде (`normal`): стоит там, где у путей Windows диск.
const UNIX_ROOT: &str = "/:";

/// Не замораживается ни по какому правилу. `image` — уже приведённый `normal`.
pub(crate) fn forbidden_image(image: &str) -> bool {
    if image.is_empty() || NEVER.contains(&file_name(image)) {
        return true;
    }
    let Some(path) = image.strip_prefix(UNIX_ROOT).and_then(|p| p.strip_prefix('\\')) else { return false };
    // части системы; /usr/local — место Homebrew и npm, не системы
    let system = ["system\\", "bin\\", "sbin\\", "library\\apple\\"].iter().any(|dir| path.starts_with(dir))
        || path.starts_with("usr\\") && !path.starts_with("usr\\local\\");
    system || NEVER_UNIX.contains(&file_name(image)) || path.split('\\').any(|part| NEVER_BUNDLES.contains(&part))
}

/// Встроенный браузер окон программ: замораживается вместе с программой, которая его запустила.
const WEBVIEW: &str = "msedgewebview2.exe";

/// Путь в одном виде: строчными буквами, с обратной чертой, без `\\?\`, `.`, `..` и повторных черт.
pub fn normal(path: &str) -> String {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    // путь macOS: корень занимает место диска, и «/:» в обратную сторону читается так же
    let (mut parts, path): (Vec<&str>, &str) = match path.strip_prefix(UNIX_ROOT).or_else(|| path.strip_prefix('/')) {
        Some(rest) => (vec![UNIX_ROOT], rest),
        None => (vec![], path),
    };
    for part in path.split(['\\', '/']) {
        match part {
            "" | "." => {}
            // диск не убирается
            ".." => {
                if parts.len() > 1 {
                    parts.pop();
                }
            }
            part => parts.push(part),
        }
    }
    parts.join("\\").to_lowercase()
}

fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// Маска годится, только если начинается с диска и хотя бы одной названной папки: `C:\**\claude.exe` не должно быть.
fn anchored(mask: &[&str]) -> bool {
    mask.len() >= 3 && mask[0].len() == 2 && mask[0].ends_with(':') && !mask[0].contains('*') && !mask[1].contains('*')
}

/// Одно имя под маску со звёздочками.
fn name_matches(mask: &str, name: &str) -> bool {
    let mut pieces = mask.split('*');
    let head = pieces.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(head) else { return false };
    let mut pieces: Vec<&str> = pieces.collect();
    let Some(tail) = pieces.pop() else { return rest.is_empty() };
    for piece in pieces {
        let Some(at) = rest.find(piece) else { return false };
        rest = &rest[at + piece.len()..];
    }
    rest.ends_with(tail)
}

fn parts_match(mask: &[String], path: &[&str]) -> bool {
    match mask.first() {
        None => path.is_empty(),
        // `**` в конце — всё внутри папки, в середине — любое число папок, в том числе ни одной
        Some(first) if first == "**" && mask.len() == 1 => !path.is_empty(),
        Some(first) if first == "**" => (0..path.len()).any(|skip| parts_match(&mask[1..], &path[skip..])),
        Some(first) => path.first().is_some_and(|name| name_matches(first, name)) && parts_match(&mask[1..], &path[1..]),
    }
}

/// Маска, разобранная на имена один раз: правила проверяются на каждом процессе при каждом опросе.
struct Mask(Vec<String>);

impl Mask {
    /// None — маска слишком широкая и не действует.
    fn new(mask: &str) -> Option<Mask> {
        let mask = normal(mask);
        let parts: Vec<&str> = mask.split('\\').collect();
        anchored(&parts).then(|| Mask(parts.into_iter().map(String::from).collect()))
    }

    fn matches(&self, path: &[&str]) -> bool {
        parts_match(&self.0, path)
    }
}

/// Аргументы командной строки по правилам Windows (как CommandLineToArgvW).
pub fn arguments(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut chars = line.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        if chars.peek().is_none() {
            return out;
        }
        let (mut arg, mut quoted) = (String::new(), false);
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() && !quoted {
                break;
            }
            chars.next();
            match c {
                '"' => quoted = !quoted,
                '\\' => {
                    let mut slashes = 1;
                    while chars.next_if_eq(&'\\').is_some() {
                        slashes += 1;
                    }
                    // перед кавычкой каждая пара черт — одна черта, нечётная черта делает кавычку обычным знаком
                    if chars.peek() == Some(&'"') {
                        arg.extend(std::iter::repeat_n('\\', slashes / 2));
                        if slashes % 2 == 1 {
                            arg.push('"');
                            chars.next();
                        }
                    } else {
                        arg.extend(std::iter::repeat_n('\\', slashes));
                    }
                }
                c => arg.push(c),
            }
        }
        out.push(arg);
    }
}

/// Скрипт, который выполняет node по такой командной строке. Только полный путь: относительный не с чем сравнить.
pub fn node_script(line: &str) -> Option<String> {
    let mut args = arguments(line).into_iter().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-r" | "--require" | "--import" | "--loader" | "--experimental-loader" | "-C" | "--conditions" => {
                args.next();
            }
            // код прямо в командной строке: скрипта нет
            "-e" | "--eval" | "-p" | "--print" => return None,
            "--" => return args.next().filter(|s| full(s)),
            a if a.starts_with('-') => {}
            _ => return Some(arg).filter(|s| full(s)),
        }
    }
    None
}

fn full(path: &str) -> bool {
    path.starts_with('/') || path.as_bytes().get(1) == Some(&b':') && matches!(path.as_bytes().get(2), Some(b'\\' | b'/'))
}

/// Процесс из снимка.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub pid: u32,
    pub parent: u32,
    /// Время создания: вместе с номером отличает процесс от занявшего тот же номер позже.
    pub created: i64,
    /// Полный путь exe; пусто, если Windows не разрешает его узнать.
    pub image: String,
    /// Командная строка, только у node.exe.
    pub command: Option<String>,
}

/// Процесс под правилом: `product` — номер в `Rules::products`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picked {
    pub pid: u32,
    pub created: i64,
    pub product: usize,
}

/// Правила, разобранные для проверки, вместе с тем, что не трогается никогда.
pub struct Judge {
    /// По каждой программе: маски exe и маски скриптов.
    products: Vec<(Vec<Mask>, Vec<Mask>)>,
    /// Папки и файлы, внутри которых не трогается ничего: сама Windows и то, что назвали правила.
    keep: Vec<String>,
}

impl Judge {
    pub fn new(rules: &Rules, windows: &str) -> Judge {
        let compile = |masks: &[String]| masks.iter().filter_map(|m| Mask::new(m)).collect();
        Judge {
            products: rules.products.iter().map(|p| (compile(&p.images), compile(&p.scripts))).collect(),
            keep: rules.keep.iter().map(String::as_str).chain([windows]).map(normal).filter(|k| !k.is_empty()).collect(),
        }
    }

    fn forbidden(&self, image: &str) -> bool {
        let inside = |dir: &String| image.strip_prefix(dir.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'));
        forbidden_image(image) || self.keep.iter().any(inside)
    }

    /// Программа этого процесса по его собственным exe и командной строке, без оглядки на родителей.
    pub fn own(&self, image: &str, command: Option<&str>) -> Option<usize> {
        let image = normal(image);
        if self.forbidden(&image) {
            return None;
        }
        let path: Vec<&str> = image.split('\\').collect();
        let by_image = self.products.iter().position(|(images, _)| images.iter().any(|m| m.matches(&path)));
        by_image.or_else(|| {
            if !matches!(file_name(&image), "node.exe" | "node") {
                return None;
            }
            let script = normal(&node_script(command?)?);
            let path: Vec<&str> = script.split('\\').collect();
            self.products.iter().position(|(_, scripts)| scripts.iter().any(|m| m.matches(&path)))
        })
    }

    /// Та же проверка по открытому описателю перед самой заморозкой: `image` прочитан с него.
    /// Встроенный браузер принадлежит программе по родству, а оно установлено при выборе.
    pub fn confirms(&self, product: usize, image: &str, command: Option<&str>) -> bool {
        let path = normal(image);
        self.own(image, command) == Some(product) || file_name(&path) == WEBVIEW && !self.forbidden(&path)
    }

    /// Встроенный браузер: его программа — у ближайшего предка, который сам не встроенный браузер.
    /// Родителем считается только созданный не позже потомка: номер мёртвого родителя мог достаться другому.
    fn webview_of(&self, start: &Seen, by_pid: &HashMap<u32, &Seen>, own: &HashMap<u32, usize>) -> Option<usize> {
        let webview = |p: &Seen| file_name(&normal(&p.image)) == WEBVIEW;
        if !webview(start) || self.forbidden(&normal(&start.image)) {
            return None;
        }
        let mut child = start;
        for _ in 0..16 {
            let parent = *by_pid.get(&child.parent).filter(|p| p.created <= child.created && p.pid != child.pid)?;
            if !webview(parent) {
                return own.get(&parent.pid).copied();
            }
            child = parent;
        }
        None
    }

    /// Все процессы под правилами.
    pub fn select(&self, processes: &[Seen]) -> Vec<Picked> {
        let by_pid: HashMap<u32, &Seen> = processes.iter().map(|p| (p.pid, p)).collect();
        let own: HashMap<u32, usize> = processes.iter().filter_map(|p| Some((p.pid, self.own(&p.image, p.command.as_deref())?))).collect();
        processes
            .iter()
            .filter_map(|p| {
                let product = own.get(&p.pid).copied().or_else(|| self.webview_of(p, &by_pid, &own))?;
                Some(Picked { pid: p.pid, created: p.created, product })
            })
            .collect()
    }
}

/// Замороженное по программам, в порядке правил. `frozen` — номер правила каждого процесса.
pub fn views(rules: &Rules, frozen: impl Iterator<Item = usize>) -> Vec<FrozenView> {
    let mut all: Vec<usize> = frozen.collect();
    all.sort_unstable();
    let mut out: Vec<(FrozenView, bool)> = vec![];
    for product in all {
        let Some(p) = rules.products.get(product) else { continue };
        let Ok(id) = p.id.parse::<AppId>() else { continue };
        match out.iter_mut().find(|(v, _)| v.id == id) {
            Some((view, cli)) => {
                view.processes += 1;
                if *cli && !p.cli {
                    (view.name, *cli) = (p.name.clone(), false);
                }
            }
            None => out.push((FrozenView { id, name: p.name.clone(), processes: 1 }, p.cli)),
        }
    }
    out.into_iter().map(|(v, _)| v).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn product(id: &str, images: &[&str]) -> Product {
        Product { id: id.into(), name: id.into(), images: images.iter().map(|s| s.to_string()).collect(), ..Product::default() }
    }

    fn rules() -> Rules {
        let mut cli = product("claude", &[r"D:\u\.local\bin\claude.exe", r"D:\u\.local\bin\claude.exe.old*"]);
        (cli.name, cli.cli) = ("Claude Code".into(), true);
        cli.scripts = vec![r"D:\u\npm\**\@anthropic-ai\claude-code\cli.js".into()];
        let mut desktop = product("claude", &[r"D:\pf\WindowsApps\Claude_*\**"]);
        desktop.name = "Claude".into();
        Rules { products: vec![desktop, cli, product("cursor", &[r"D:\u\Programs\cursor\**"])], keep: vec![r"D:\u\AIRoute".into()] }
    }

    fn seen(pid: u32, parent: u32, created: i64, image: &str) -> Seen {
        Seen { pid, parent, created, image: image.into(), command: None }
    }

    fn pick(processes: &[Seen]) -> Vec<(u32, usize)> {
        Judge::new(&rules(), r"D:\Windows").select(processes).iter().map(|p| (p.pid, p.product)).collect()
    }

    #[test]
    fn masks() {
        let yes = |mask: &str, path: &str| Mask::new(mask).is_some_and(|m| m.matches(&normal(path).split('\\').collect::<Vec<_>>()));
        assert!(yes(r"C:\a\b.exe", r"\\?\C:\A\.\x\..\B.EXE"));
        assert!(yes(r"C:\a\Claude_*\**", r"C:\a\Claude_1.2_x64\app\resources\x.exe"));
        assert!(yes(r"C:\a\**\codex.exe", r"C:\a\codex.exe"), "ни одной папки между — тоже подходит");
        assert!(yes(r"C:\a\**\@openai\**\codex.exe", r"C:\a\n\@openai\codex-win32\vendor\bin\codex.exe"));
        assert!(yes(r"C:\a\codex-*-pc-windows-msvc.exe", r"C:\a\codex-x86_64-pc-windows-msvc.exe"));
        assert!(yes(r"C:\a\claude.exe.old*", r"C:\a\claude.exe.old.1798000000"));
        assert!(!yes(r"C:\a\claude.exe", r"C:\b\claude.exe"));
        assert!(!yes(r"C:\a\Claude_*\**", r"C:\a\Claude_1.2"), "сама папка — не файл внутри неё");
        assert!(!yes(r"C:\a\Claude_*\x.exe", r"C:\a\Claude_1\y\x.exe"), "звёздочка не переходит через черту");
        for broad in [r"C:\**\claude.exe", r"C:\*\claude.exe", r"**\claude.exe", r"C:\claude.exe", r"claude.exe", r"\\srv\share\a\claude.exe", ""] {
            assert!(!yes(broad, r"C:\claude.exe") && !yes(broad, r"C:\a\claude.exe"), "слишком широкая маска: {broad}");
        }
    }

    #[test]
    fn command_lines() {
        assert_eq!(arguments(r#""C:\Program Files\n\node.exe"  a "b c" d\"e f\\"g h""#), [r"C:\Program Files\n\node.exe", "a", "b c", "d\"e", r"f\g h"]);
        assert_eq!(node_script(r#"node "C:\u\npm\\node_modules\x\cli.js" --flag"#).as_deref(), Some(r"C:\u\npm\\node_modules\x\cli.js"));
        assert_eq!(node_script(r"node --max-old-space-size=4096 -r C:\hook.js C:\a\cli.js").as_deref(), Some(r"C:\a\cli.js"));
        for none in ["node", "node cli.js", r"node -e C:\a\cli.js", r#"node -p "1""#, r"node --version"] {
            assert_eq!(node_script(none), None, "{none}");
        }
    }

    #[test]
    fn the_path_decides_not_the_name() {
        let found = pick(&[
            seen(1, 0, 1, r"D:\pf\WindowsApps\Claude_1\app\Claude.exe"),
            seen(2, 0, 1, r"D:\u\.local\bin\claude.exe"),
            seen(3, 0, 1, r"D:\u\.local\bin\claude.exe.old.17"),
            seen(4, 0, 1, r"D:\elsewhere\claude.exe"),
            seen(5, 0, 1, r"D:\u\Programs\cursor\resources\rg.exe"),
            seen(6, 0, 1, ""),
        ]);
        assert_eq!(found, [(1, 0), (2, 1), (3, 1), (5, 2)]);
    }

    #[test]
    fn shells_terminals_browsers_windows_and_airoute_are_never_touched() {
        let inside = |name: &str| seen(1, 0, 1, &format!(r"D:\u\Programs\cursor\{name}"));
        for name in ["cmd.exe", "PowerShell.exe", "bash.exe", "conhost.exe", "OpenConsole.exe", "chrome.exe", "msedge.exe", "Code.exe", "airoute.exe", "airoute-guard.exe", "sing-box.exe"] {
            assert_eq!(pick(&[inside(name)]), [], "{name}");
        }
        let mut wide = rules();
        wide.products.push(product("x", &[r"D:\Windows\System32\**", r"D:\u\AIRoute\**"]));
        let judge = Judge::new(&wide, r"D:\Windows");
        assert!(judge.confirms(2, r"D:\u\Programs\cursor\a.exe", None) && !judge.confirms(0, r"D:\u\Programs\cursor\a.exe", None));
        assert!(judge.confirms(0, r"D:\pf\msedgewebview2.exe", None) && !judge.confirms(0, r"D:\Windows\msedgewebview2.exe", None));
        assert_eq!(judge.own(r"D:\Windows\System32\notepad.exe", None), None, "часть Windows не трогается и по правилу");
        assert_eq!(judge.own(r"D:\u\AIRoute\tool.exe", None), None, "папка AIRoute не трогается и по правилу");
    }

    /// Инструмент под замороженной программой для терминала остаётся работать: заморожено только своё.
    #[test]
    fn tools_started_by_a_program_are_left_running() {
        let found = pick(&[
            seen(10, 0, 100, r"D:\u\.local\bin\claude.exe"),
            seen(11, 10, 101, r"D:\Windows\System32\cmd.exe"),
            seen(12, 11, 102, r"D:\dev\cargo.exe"),
            seen(13, 10, 103, r"D:\dev\node.exe"),
        ]);
        assert_eq!(found, [(10, 1)]);
    }

    #[test]
    fn webview_follows_the_program_that_started_it() {
        const VIEW: &str = r"D:\pf\EdgeWebView\msedgewebview2.exe";
        let found = pick(&[
            seen(10, 0, 100, r"D:\pf\WindowsApps\Claude_1\app\Claude.exe"),
            seen(11, 10, 101, VIEW),
            seen(12, 11, 102, VIEW),
            // встроенный браузер чужой программы
            seen(20, 0, 100, r"D:\other\app.exe"),
            seen(21, 20, 101, VIEW),
            // через оболочку связь не тянется
            seen(30, 10, 101, r"D:\Windows\System32\cmd.exe"),
            seen(31, 30, 102, VIEW),
            // родитель «моложе» потомка: это уже другой процесс с тем же номером
            seen(40, 10, 50, VIEW),
        ]);
        assert_eq!(found, [(10, 0), (11, 0), (12, 0)]);
    }

    #[test]
    fn node_is_recognised_by_its_script_only() {
        let node = |pid, command: &str| Seen { command: Some(command.into()), ..seen(pid, 0, 1, r"D:\dev\node.exe") };
        let found = pick(&[
            node(1, r#""D:\dev\node.exe" "D:\u\npm\node_modules\@anthropic-ai\claude-code\cli.js""#),
            node(2, r"node D:\project\server.js --config D:\u\npm\node_modules\@anthropic-ai\claude-code\cli.js"),
            node(3, r"node node_modules\@anthropic-ai\claude-code\cli.js"),
            seen(4, 0, 1, r"D:\dev\node.exe"),
        ]);
        assert_eq!(found, [(1, 1)]);
    }

    #[test]
    fn frozen_processes_are_shown_by_program() {
        let shown = |frozen: &[usize]| views(&rules(), frozen.iter().copied()).into_iter().map(|v| (v.id, v.name, v.processes)).collect::<Vec<_>>();
        assert_eq!(shown(&[]), []);
        assert_eq!(shown(&[1]), [(AppId::Claude, "Claude Code".into(), 1)]);
        assert_eq!(shown(&[2, 1, 0, 0]), [(AppId::Claude, "Claude".into(), 3), (AppId::Cursor, "cursor".into(), 1)]);
    }
}

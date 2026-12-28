//! Откуда берутся правила: те же места, где программы ищет остальная AIRoute. `rules` работает только с
//! переданными папками (тесты дают временные). Настоящий компьютер читает лишь `system_rules`, и только в выпускной
//! сборке: в отладочной и в тестах этого кода нет, поэтому добраться до настоящих программ из них нечем.

use super::rules::{normal, Product, Rules};
use crate::tools::{self, Tool};
use std::path::{Path, PathBuf};

pub struct Places {
    pub tools: tools::Places,
    /// Папки установленных программ с окнами по обнаружению (реестр, пакеты Store): (id, папка).
    pub installed: Vec<(String, PathBuf)>,
}

/// Правила настоящего компьютера для программ `ids`. `keep` — что не трогать (папка самой AIRoute).
#[cfg(any(test, debug_assertions))]
pub fn system_rules(_ids: &[&str], _keep: Vec<String>) -> Rules {
    Rules::default()
}

/// Правила настоящего компьютера для программ `ids`. `keep` — что не трогать (папка самой AIRoute).
/// С AIROUTE_HOME программа работает с чужими настройками (проверки): настоящие программы она не трогает.
#[cfg(not(any(test, debug_assertions)))]
pub fn system_rules(ids: &[&str], keep: Vec<String>) -> Rules {
    if std::env::var_os("AIROUTE_HOME").is_some() {
        return Rules::default();
    }
    #[cfg(any(windows, target_os = "macos"))]
    let installed = crate::platform::APPS
        .iter()
        .filter(|a| ids.contains(&a.id))
        .flat_map(|a| crate::platform::install_dirs(a).into_iter().map(|d| (a.id.to_string(), d)))
        .collect();
    #[cfg(not(any(windows, target_os = "macos")))]
    let installed = vec![];
    rules(&Places { tools: tools::Places::system(), installed }, ids, keep)
}

/// Маски без повторов.
#[derive(Default)]
struct Masks(Vec<String>);

impl Masks {
    /// `base\tail` и то же под настоящим путём папки: путь запущенного exe Windows отдаёт уже без переходов
    /// (так установлен, например, Codex: его обычная папка — ссылка в ~\.codex).
    fn add(&mut self, base: &Path, tail: &str) {
        for base in [Some(base.to_path_buf()), std::fs::canonicalize(base).ok()].into_iter().flatten() {
            let mask = normal(&format!("{}\\{tail}", base.display()));
            if !self.0.contains(&mask) {
                self.0.push(mask);
            }
        }
    }
}

/// Папка, целиком отданная под правило, не должна оказаться общей: всей домашней папкой, Program Files и т. п.
fn shared(dir: &Path, t: &tools::Places) -> bool {
    #[cfg(target_os = "macos")]
    if super::places_mac::shared(dir, t) {
        return true;
    }
    let common = [&t.home, &t.local, &t.roaming, &t.program_files, &t.local.join("Programs"), &t.program_files.join("WindowsApps")];
    let dir = normal(&dir.to_string_lossy());
    dir.split('\\').count() < 2 || common.iter().any(|c| format!("{}\\", normal(&c.to_string_lossy())).starts_with(&format!("{dir}\\")))
}

#[cfg(not(target_os = "macos"))]
/// Папки, в `node_modules` которых ставят программы npm и похожие на него: сама папка и глубина под ней.
fn npm_roots(t: &tools::Places, shim: &str) -> Vec<(PathBuf, &'static str)> {
    let mut roots = vec![
        (t.roaming.join("npm"), ""),
        (t.local.join("pnpm"), r"**\"),
        (t.home.join(".bun"), r"**\"),
        (t.local.join("Volta"), r"**\"),
        (t.home.join("scoop"), r"**\"),
    ];
    // своя папка npm (prefix, nvm и т. п.) видна по тому, что в ней лежит запускающий файл и она есть в PATH
    roots.extend(t.path.iter().filter(|d| d.join(format!("{shim}.cmd")).is_file()).map(|d| (d.clone(), "")));
    roots
}

#[cfg(target_os = "macos")]
fn desktop(places: &Places, id: &str) -> Masks {
    let mut m = Masks::default();
    for (base, tail) in super::places_mac::desktop(&places.tools, id) {
        m.add(&base, &tail);
    }
    for (_, dir) in places.installed.iter().filter(|(of, dir)| of == id && !shared(dir, &places.tools)) {
        m.add(dir, "**");
    }
    m
}

#[cfg(target_os = "macos")]
fn terminal(t: &tools::Places, tool: Tool) -> (Masks, Masks) {
    let (mut exe, mut script) = (Masks::default(), Masks::default());
    let (exes, scripts) = super::places_mac::terminal(t, tool);
    for (base, tail) in exes {
        exe.add(&base, &tail);
    }
    for (base, tail) in scripts {
        script.add(&base, &tail);
    }
    (exe, script)
}

#[cfg(not(target_os = "macos"))]
fn desktop(places: &Places, id: &str) -> Masks {
    let t = &places.tools;
    let store = t.program_files.join("WindowsApps");
    let programs = t.local.join("Programs");
    let mut m = Masks::default();
    match id {
        "claude" => {
            m.add(&store, r"Claude_*\**");
            m.add(&t.local, r"AnthropicClaude\**");
            // собственные копии Claude Code, которые запускает программа с окном
            m.add(&t.roaming, r"Claude\claude-code\**\claude.exe");
            m.add(&t.local, r"Claude-Data\*\claude-code\**\claude.exe");
        }
        "chatgpt" => {
            m.add(&store, r"OpenAI.Codex_*\**");
            // node и python, на которых приложение выполняет задачи
            m.add(&store, r"OpenAI.CodexPrimaryRuntime*\**");
            m.add(&store, r"OpenAI.ChatGPT*\**");
            m.add(&t.local, r"OpenAI\Codex\**");
            m.add(&t.codex_home, r"plugins\.plugin-appserver\**");
        }
        "antigravity" => {
            m.add(&programs, r"Antigravity\**");
            m.add(&t.program_files, r"Antigravity\**");
            m.add(&programs, r"Antigravity IDE\**");
            m.add(&t.program_files, r"Antigravity IDE\**");
            m.add(&store, r"*Antigravity*\**");
        }
        "cursor" => {
            m.add(&programs, r"cursor\**");
            m.add(&t.program_files, r"cursor\**");
        }
        _ => {}
    }
    for (_, dir) in places.installed.iter().filter(|(of, dir)| of == id && !shared(dir, t)) {
        m.add(dir, "**");
    }
    m
}

#[cfg(not(target_os = "macos"))]
/// Программа для терминала: (маски exe, маски скриптов node).
fn terminal(t: &tools::Places, tool: Tool) -> (Masks, Masks) {
    let (mut exe, mut script) = (Masks::default(), Masks::default());
    let winget = [t.local.join("Microsoft").join("WinGet").join("Packages"), t.program_files.join("WinGet").join("Packages")];
    match tool {
        Tool::ClaudeCode => {
            // обновляясь, Claude Code переименовывает запущенный exe
            let bin = t.home.join(".local").join("bin");
            exe.add(&bin, "claude.exe");
            exe.add(&bin, "claude.exe.old*");
            for packages in &winget {
                exe.add(packages, r"Anthropic.ClaudeCode_*\claude.exe");
                exe.add(packages, r"Anthropic.ClaudeCode_*\claude.exe.old*");
            }
            let old = t.claude_home.join("local");
            exe.add(&old, r"**\claude.exe");
            script.add(&old, r"**\@anthropic-ai\claude-code\cli.js");
            for (root, deep) in npm_roots(t, "claude") {
                exe.add(&root, &format!(r"{deep}node_modules\@anthropic-ai\**\claude.exe"));
                exe.add(&root, &format!(r"{deep}node_modules\@anthropic-ai\**\claude.exe.old*"));
                script.add(&root, &format!(r"{deep}node_modules\@anthropic-ai\claude-code\cli.js"));
            }
            // расширения редакторов: замораживается Claude Code, сам редактор работает
            for editor in [".vscode", ".vscode-insiders", ".cursor"] {
                exe.add(&t.home.join(editor).join("extensions"), r"anthropic.claude-code-*\**\claude.exe");
            }
        }
        Tool::CodexCli => {
            exe.add(&t.local.join("Programs").join("OpenAI").join("Codex").join("bin"), "codex.exe");
            // установщик OpenAI и фоновая служба Codex
            exe.add(&t.codex_home, r"packages\**\codex.exe");
            exe.add(&t.codex_home, r"packages\**\codex-*-pc-windows-msvc.exe");
            if let Some(dir) = &t.codex_install {
                exe.add(dir, "codex.exe");
            }
            for packages in &winget {
                exe.add(packages, r"OpenAI.Codex_*\codex.exe");
                exe.add(packages, r"OpenAI.Codex_*\codex-*-pc-windows-msvc.exe");
            }
            for (root, deep) in npm_roots(t, "codex") {
                exe.add(&root, &format!(r"{deep}node_modules\@openai\**\codex.exe"));
                script.add(&root, &format!(r"{deep}node_modules\@openai\codex\bin\codex.js"));
            }
        }
    }
    // то, что нашло обнаружение: например, копия по своему пути из PATH
    if let Some(found) = tools::find(tool, t).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))) {
        if let (Some(dir), Some(name)) = (found.parent(), found.file_name()) {
            exe.add(dir, &name.to_string_lossy());
            exe.add(dir, &format!("{}.old*", name.to_string_lossy()));
        }
    }
    (exe, script)
}

/// Правила для программ `ids` (как в окне) по переданным местам.
pub fn rules(places: &Places, ids: &[&str], keep: Vec<String>) -> Rules {
    let mut products = vec![];
    for app in crate::platform::APPS.iter().filter(|a| ids.contains(&a.id)) {
        let images = desktop(places, app.id).0;
        products.push(Product { id: app.id.into(), name: app.name.into(), cli: false, images, scripts: vec![] });
        let tool = match app.id {
            "claude" => Tool::ClaudeCode,
            "chatgpt" => Tool::CodexCli,
            _ => continue,
        };
        let (exe, script) = terminal(&places.tools, tool);
        products.push(Product { id: app.id.into(), name: tool.name().into(), cli: true, images: exe.0, scripts: script.0 });
    }
    Rules { products, keep }
}

// проверки на раскладке Windows; раскладка macOS — в places_mac
#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::super::rules::Judge;
    use super::*;

    fn places(root: &Path) -> Places {
        let tools = tools::Places {
            home: root.join("home"),
            local: root.join("local"),
            roaming: root.join("roaming"),
            program_files: root.join("pf"),
            codex_home: root.join("home").join(".codex"),
            claude_home: root.join("home").join(".claude"),
            codex_install: None,
            path: vec![root.join("prefix")],
        };
        Places { tools, installed: vec![("cursor".into(), root.join("disk-d").join("Cursor")), ("antigravity".into(), root.join("local"))] }
    }

    #[test]
    fn a_test_build_never_gets_the_rules_of_this_computer() {
        assert_eq!(system_rules(&["claude", "chatgpt", "antigravity", "cursor"], vec![]), Rules::default());
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "пути устроены как в Windows; правила для macOS — WP4")]
    fn every_known_place_of_every_program_is_covered() {
        let dir = tempfile::Builder::new().prefix("airoute-test-places-").tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("prefix")).unwrap();
        std::fs::write(root.join("prefix/claude.cmd"), b"").unwrap();
        let rules = rules(&places(root), &["claude", "chatgpt", "antigravity", "cursor"], vec![]);
        let judge = Judge::new(&rules, r"C:\Windows");
        let cases = [
            (r"pf\WindowsApps\Claude_1.0_x64__a\app\Claude.exe", "Claude"),
            (r"pf\WindowsApps\Claude_1.0_x64__a\app\resources\helper\node.exe", "Claude"),
            (r"local\Claude-Data\claude_x\claude-code\2.1.3\ab12\claude.exe", "Claude"),
            (r"roaming\Claude\claude-code\2.1.3\claude.exe", "Claude"),
            (r"home\.local\bin\claude.exe", "Claude Code"),
            (r"home\.local\bin\claude.exe.old.1798000000", "Claude Code"),
            (r"local\Microsoft\WinGet\Packages\Anthropic.ClaudeCode_x\claude.exe", "Claude Code"),
            (r"roaming\npm\node_modules\@anthropic-ai\claude-code\bin\claude.exe", "Claude Code"),
            (r"local\pnpm\global\5\.pnpm\a\node_modules\@anthropic-ai\claude-code\bin\claude.exe", "Claude Code"),
            (r"prefix\node_modules\@anthropic-ai\claude-code\bin\claude.exe", "Claude Code"),
            (r"home\.vscode\extensions\anthropic.claude-code-2.1.3\resources\native-binary\claude.exe", "Claude Code"),
            (r"pf\WindowsApps\OpenAI.Codex_1_x64__b\app\ChatGPT.exe", "ChatGPT"),
            (r"pf\WindowsApps\OpenAI.ChatGPT-Desktop_1_x64__b\app\ChatGPT.exe", "ChatGPT"),
            (r"local\OpenAI\Codex\bin\77aa\codex.exe", "ChatGPT"),
            (r"home\.codex\plugins\.plugin-appserver\codex.exe", "ChatGPT"),
            (r"local\Programs\OpenAI\Codex\bin\codex.exe", "Codex CLI"),
            (r"home\.codex\packages\standalone\releases\1-x\bin\codex.exe", "Codex CLI"),
            (r"home\.codex\packages\app-server-daemon\releases\1-x\bin\codex.exe", "Codex CLI"),
            (r"roaming\npm\node_modules\@openai\codex\node_modules\@openai\codex-win32-x64\vendor\x86\bin\codex.exe", "Codex CLI"),
            (r"local\Microsoft\WinGet\Packages\OpenAI.Codex_x\codex-x86_64-pc-windows-msvc.exe", "Codex CLI"),
            (r"local\Programs\Antigravity\Antigravity.exe", "Antigravity"),
            (r"local\Programs\Antigravity IDE\Antigravity IDE.exe", "Antigravity"),
            (r"pf\Antigravity IDE\resources\app\bin\helper.exe", "Antigravity"),
            (r"pf\WindowsApps\OpenAI.CodexPrimaryRuntime.v26-1_1_x64__c\node\bin\node.exe", "ChatGPT"),
            (r"local\Programs\cursor\Cursor.exe", "Grok Build"),
            (r"disk-d\Cursor\resources\app\bin\tool.exe", "Grok Build"),
        ];
        for (path, want) in cases {
            let found = judge.own(&root.join(path).to_string_lossy(), None).map(|i| rules.products[i].name.as_str());
            assert_eq!(found, Some(want), "{path}");
        }
        let script = |path: &str| judge.own(r"D:\node.exe", Some(&format!("node \"{}\"", root.join(path).display()))).map(|i| rules.products[i].name.as_str());
        assert_eq!(script(r"roaming\npm\node_modules\@anthropic-ai\claude-code\cli.js"), Some("Claude Code"));
        assert_eq!(script(r"home\.claude\local\node_modules\@anthropic-ai\claude-code\cli.js"), Some("Claude Code"));
        assert_eq!(script(r"roaming\npm\node_modules\@openai\codex\bin\codex.js"), Some("Codex CLI"));
        assert_eq!(script(r"roaming\npm\node_modules\typescript\bin\tsc"), None);

        // общие папки, оболочки и соседи не подходят; обнаружение, назвавшее общую папку, не учитывается
        let left = [
            r"local\other\app.exe",
            r"local\app.exe",
            r"home\.local\bin\uv.exe",
            r"home\.codex\.sandbox-bin\codex.exe",
            r"home\.vscode\extensions\anthropic.claude-code-2\cmd.exe",
            r"pf\WindowsApps\Microsoft.PowerShell_7\pwsh.exe",
            r"roaming\npm\node_modules\other\claude.exe",
            r"prefix\claude.exe.bak",
        ];
        for path in left {
            assert_eq!(judge.own(&root.join(path).to_string_lossy(), None), None, "{path}");
        }
    }

    #[test]
    fn a_program_switched_off_is_not_in_the_rules() {
        let dir = tempfile::Builder::new().prefix("airoute-test-places-").tempdir().unwrap();
        let shown = |ids: &[&str]| rules(&places(dir.path()), ids, vec![]).products.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!(shown(&["chatgpt"]), ["ChatGPT", "Codex CLI"]);
        assert_eq!(shown(&["claude", "cursor"]), ["Claude", "Claude Code", "Grok Build"]);
        assert!(shown(&[]).is_empty());
    }
}

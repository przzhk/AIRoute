//! Программы для терминала, которые идут вместе с Claude и ChatGPT: Claude Code и Codex CLI.
//! Здесь — стоят ли они и запущены ли; установка по кнопке (и программ с окнами) — в tools/install.rs и
//! tools/desktop.rs, работа с самим компьютером — в tools/computer.rs.
//!
//! Наличие папки ~/.claude или ~/.codex установкой не считается: её заводят и программы с окнами, и она остаётся
//! после удаления.
//!
//! `Places` на macOS: `local` и `roaming` — ~/Library/Application Support, `program_files` — /Applications.

pub mod computer;
pub mod desktop;
pub mod install;
pub mod stale;

use crate::config::home_dir;
use crate::platform;
use airoute_contract::Installable;
pub use airoute_contract::Tool;
use std::path::{Path, PathBuf};

/// Где искать. Собирается из окружения один раз на поиск, а в тестах — из временной папки.
#[derive(Clone, Debug, Default)]
pub struct Places {
    pub home: PathBuf,
    /// %LOCALAPPDATA%
    pub local: PathBuf,
    /// %APPDATA%
    pub roaming: PathBuf,
    pub program_files: PathBuf,
    pub codex_home: PathBuf,
    /// Папка настроек Claude Code: CLAUDE_CONFIG_DIR или ~/.claude.
    pub claude_home: PathBuf,
    /// CODEX_INSTALL_DIR: другая папка для codex.exe у установщика OpenAI.
    pub codex_install: Option<PathBuf>,
    /// PATH из реестра и этого процесса: у значка в трее свой PATH устаревает сразу после установки.
    pub path: Vec<PathBuf>,
}

impl Places {
    pub fn system() -> Places {
        let home = home_dir();
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        // у программы, запущенной из Finder, PATH короткий: папки Homebrew добавляются сами
        let extra = if cfg!(target_os = "macos") { "/opt/homebrew/bin:/usr/local/bin" } else { "" };
        let lists = [platform::get_user_path().unwrap_or_default(), platform::machine_path(), std::env::var("PATH").unwrap_or_default(), extra.into()];
        let (local, roaming, program_files) = if cfg!(target_os = "macos") {
            let support = home.join("Library").join("Application Support");
            (support.clone(), var("APPDATA").unwrap_or(support), PathBuf::from("/Applications"))
        } else {
            (
                var("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local")),
                var("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming")),
                var("ProgramFiles").unwrap_or_else(|| PathBuf::from(r"C:\Program Files")),
            )
        };
        Places {
            local,
            roaming,
            program_files,
            codex_home: crate::integrations::codex_home(),
            claude_home: crate::integrations::claude_home(),
            codex_install: var("CODEX_INSTALL_DIR"),
            path: path_dirs(&lists),
            home,
        }
    }
}

/// Папки из нескольких списков PATH по порядку, без пустых и повторов.
fn path_dirs(lists: &[String]) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    lists
        .iter()
        .flat_map(std::env::split_paths)
        .map(|d| PathBuf::from(platform::expand_vars(&d.to_string_lossy())))
        .filter(|d| !d.as_os_str().is_empty() && seen.insert(d.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()))
        .collect()
}

/// Путь строчными буквами с обратной чертой: так сравниваются части путей Windows.
fn normal(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// Тёзки из программ с окнами и собственные обёртки: это не программы для терминала.
fn foreign(tool: Tool, path: &Path) -> bool {
    let p = normal(path);
    // в macOS программы с окнами и их копии Claude Code и Codex лежат внутри пакетов .app
    if cfg!(target_os = "macos") && p.contains(".app\\contents\\") {
        return true;
    }
    let parts: &[&str] = match tool {
        // приложение Claude и его копия Claude Code, расширение VS Code
        Tool::ClaudeCode => &["\\windowsapps\\", "\\anthropicclaude\\", "\\claude-data\\", "\\claude\\claude-code\\", "\\extensions\\anthropic."],
        // приложение ChatGPT со своими копиями codex.exe, служебные копии песочницы, обёртка AIRoute до 2.5
        Tool::CodexCli => &["\\windowsapps\\", "\\local\\openai\\", "\\.plugin-appserver\\", "\\.sandbox-bin\\", "\\.codex-proxy\\", "\\chatgpt"],
    };
    // программа с окном на Electron: рядом с exe лежит resources\app.asar
    parts.iter().any(|part| p.contains(part)) || path.parent().is_some_and(|d| d.join("resources").join("app.asar").is_file())
}

/// Подпапки с именем на `prefix` (пакеты WinGet: имя кончается идентификатором источника).
fn subfolders(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().to_lowercase().starts_with(&prefix.to_lowercase()))
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

/// Где программа может лежать, по порядку: сначала её обычное место, потом менеджеры пакетов и PATH.
fn candidates(tool: Tool, p: &Places) -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        return mac_candidates(tool, p);
    }
    let winget = [p.local.join("Microsoft").join("WinGet"), p.program_files.join("WinGet")];
    let shims = [
        p.roaming.join("npm"),
        p.local.join("pnpm"),
        p.home.join(".bun").join("bin"),
        p.local.join("Volta").join("bin"),
        p.home.join("scoop").join("shims"),
    ];
    let (stem, mut list) = match tool {
        Tool::ClaudeCode => {
            let mut list = vec![p.home.join(".local").join("bin").join("claude.exe")];
            for root in &winget {
                list.push(root.join("Links").join("claude.exe"));
                list.extend(subfolders(&root.join("Packages"), "Anthropic.ClaudeCode_").into_iter().map(|d| d.join("claude.exe")));
            }
            // прежняя установка npm в саму папку настроек
            let old = p.claude_home.join("local");
            list.extend([old.join("claude.exe"), old.join("claude.cmd")]);
            ("claude", list)
        }
        Tool::CodexCli => {
            let usual = p.local.join("Programs").join("OpenAI").join("Codex").join("bin");
            let current = p.codex_home.join("packages").join("standalone").join("current");
            let mut list: Vec<PathBuf> = p.codex_install.iter().map(|d| d.join("codex.exe")).collect();
            list.extend([usual.join("codex.exe"), current.join("bin").join("codex.exe"), current.join("codex.exe")]);
            for root in &winget {
                list.push(root.join("Links").join("codex.exe"));
                for package in subfolders(&root.join("Packages"), "OpenAI.Codex_") {
                    list.extend(["x86_64", "aarch64"].map(|arch| package.join(format!("codex-{arch}-pc-windows-msvc.exe"))));
                }
            }
            ("codex", list)
        }
    };
    for dir in shims.iter().chain(&p.path) {
        list.extend(["exe", "cmd", "bat"].map(|ext| dir.join(format!("{stem}.{ext}"))));
    }
    list
}

/// То же для macOS: своя установка, затем npm и похожие на него, затем PATH (в нём и Homebrew).
fn mac_candidates(tool: Tool, p: &Places) -> Vec<PathBuf> {
    let usual = p.home.join(".local").join("bin");
    let (name, mut list) = match tool {
        Tool::ClaudeCode => ("claude", vec![usual.join("claude"), p.claude_home.join("local").join("claude")]),
        Tool::CodexCli => {
            let current = p.codex_home.join("packages").join("standalone").join("current");
            let mut list: Vec<PathBuf> = p.codex_install.iter().map(|d| d.join("codex")).collect();
            list.extend([usual.join("codex"), current.join("bin").join("codex"), current.join("codex")]);
            ("codex", list)
        }
    };
    let shims = [".npm-global/bin", "Library/pnpm", ".bun/bin", ".volta/bin"].map(|d| p.home.join(d));
    let nvm = subfolders(&p.home.join(".nvm/versions/node"), "v").into_iter().map(|d| d.join("bin"));
    list.extend(shims.into_iter().chain(nvm).chain(p.path.iter().cloned()).map(|d| d.join(name)));
    list
}

/// Название того, что ставится, для сообщений и журнала.
pub fn name(target: Installable) -> &'static str {
    match target {
        Installable::Tool(tool) => tool.name(),
        Installable::App(app) => platform::APPS.iter().find(|a| a.app_id() == app).map_or(app.as_str(), |a| a.name),
    }
}

/// Файл программы, если она стоит.
pub fn find(tool: Tool, places: &Places) -> Option<PathBuf> {
    // в macOS ссылка из /usr/local/bin может вести внутрь программы с окном
    let inside_app = |p: &Path| cfg!(target_os = "macos") && std::fs::canonicalize(p).is_ok_and(|real| foreign(tool, &real));
    candidates(tool, places).into_iter().find(|p| !foreign(tool, p) && p.is_file() && !inside_app(p))
}

pub fn installed(tool: Tool) -> bool {
    find(tool, &Places::system()).is_some()
}

/// Имя файла процесса программы. Обновляющийся Claude Code остаётся запущенным под прежним именем.
fn is_process_name(tool: Tool, name: &str) -> bool {
    let name = name.to_lowercase();
    if cfg!(target_os = "macos") {
        return match tool {
            Tool::ClaudeCode => name == "claude",
            Tool::CodexCli => name == "codex" || (name.starts_with("codex-") && name.ends_with("-apple-darwin")),
        };
    }
    match tool {
        Tool::ClaudeCode => name == "claude.exe" || name.starts_with("claude.exe.old."),
        Tool::CodexCli => name == "codex.exe" || (name.starts_with("codex-") && name.ends_with("-pc-windows-msvc.exe")),
    }
}

/// Процесс с этим полным путём — программа для терминала, а не тёзка из программы с окном.
pub fn is_process(tool: Tool, image: &str) -> bool {
    let path = Path::new(image);
    let name = normal(path);
    let own = is_process_name(tool, name.rsplit('\\').next().unwrap_or_default());
    // своя установка Claude Code в macOS: файл называется номером версии
    let versioned = cfg!(target_os = "macos") && tool == Tool::ClaudeCode && name.contains("\\.local\\share\\claude\\versions\\");
    (own || versioned) && !foreign(tool, path)
}

pub fn running(tool: Tool) -> bool {
    let versioned = |name: &str| cfg!(target_os = "macos") && tool == Tool::ClaudeCode && install::is_version(name);
    platform::process_images(|name| is_process_name(tool, name) || versioned(name)).iter().any(|image| is_process(tool, image))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Tool; 2] = [Tool::ClaudeCode, Tool::CodexCli];

    fn places(root: &Path) -> Places {
        Places {
            home: root.join("home"),
            local: root.join("local"),
            roaming: root.join("roaming"),
            program_files: root.join("pf"),
            codex_home: root.join("home").join(".codex"),
            claude_home: root.join("home").join(".claude"),
            codex_install: None,
            path: vec![root.join("onpath")],
        }
    }

    fn put(path: PathBuf) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"x").unwrap();
        path
    }

    #[test]
    fn nothing_is_installed_in_an_empty_home_even_with_settings_folders() {
        let dir = tempfile::tempdir().unwrap();
        let p = places(dir.path());
        std::fs::create_dir_all(p.home.join(".claude")).unwrap();
        std::fs::create_dir_all(&p.codex_home).unwrap();
        for tool in ALL {
            assert_eq!(find(tool, &p), None, "{tool:?}");
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn every_way_of_installing_is_found() {
        type Where = fn(&Places) -> PathBuf;
        let cases: [(Tool, Where); 12] = [
            (Tool::ClaudeCode, |p| p.home.join(".local/bin/claude.exe")),
            (Tool::ClaudeCode, |p| p.local.join("Microsoft/WinGet/Links/claude.exe")),
            (Tool::ClaudeCode, |p| p.local.join("Microsoft/WinGet/Packages/Anthropic.ClaudeCode_x/claude.exe")),
            (Tool::ClaudeCode, |p| p.roaming.join("npm/claude.cmd")),
            (Tool::ClaudeCode, |p| p.home.join(".claude/local/claude.cmd")),
            (Tool::ClaudeCode, |p| p.path[0].join("claude.exe")),
            (Tool::CodexCli, |p| p.local.join("Programs/OpenAI/Codex/bin/codex.exe")),
            (Tool::CodexCli, |p| p.codex_home.join("packages/standalone/current/bin/codex.exe")),
            (Tool::CodexCli, |p| p.local.join("Microsoft/WinGet/Packages/OpenAI.Codex_x/codex-x86_64-pc-windows-msvc.exe")),
            (Tool::CodexCli, |p| p.roaming.join("npm/codex.cmd")),
            (Tool::CodexCli, |p| p.home.join("scoop/shims/codex.exe")),
            (Tool::CodexCli, |p| p.path[0].join("codex.cmd")),
        ];
        for (tool, place) in cases {
            let dir = tempfile::tempdir().unwrap();
            let p = places(dir.path());
            let file = put(place(&p));
            assert_eq!(find(tool, &p), Some(file.clone()), "{}", file.display());
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn desktop_programs_and_the_old_wrapper_are_not_the_tools() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = places(dir.path());
        let namesakes = [
            (Tool::ClaudeCode, dir.path().join("WindowsApps/claude.exe")),
            (Tool::ClaudeCode, dir.path().join("AnthropicClaude/claude.exe")),
            (Tool::CodexCli, dir.path().join(".codex-proxy/bin/codex.cmd")),
            (Tool::CodexCli, dir.path().join("Local/OpenAI/Codex/bin/abc/codex.exe")),
            (Tool::CodexCli, dir.path().join("desk/codex.exe")),
        ];
        put(dir.path().join("desk/resources/app.asar"));
        for (tool, file) in namesakes {
            p.path = vec![put(file).parent().unwrap().to_path_buf()];
            assert_eq!(find(tool, &p), None, "{:?}", p.path);
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn process_names_and_paths() {
        for (tool, image, ours) in [
            (Tool::ClaudeCode, r"C:\Users\u\.local\bin\claude.exe", true),
            (Tool::ClaudeCode, r"C:\Users\u\.local\bin\claude.exe.old.1798000000", true),
            (Tool::ClaudeCode, r"C:\Users\u\AppData\Roaming\npm\node_modules\@anthropic-ai\claude-code\bin\claude.exe", true),
            (Tool::ClaudeCode, r"C:\Program Files\WindowsApps\Claude_1\app\Claude.exe", false),
            (Tool::ClaudeCode, r"C:\Users\u\AppData\Local\Claude-Data\claude_x\claude-code\2.1\h\claude.exe", false),
            (Tool::ClaudeCode, r"C:\Users\u\AppData\Roaming\Claude\claude-code\2.1\claude.exe", false),
            (Tool::ClaudeCode, r"C:\Users\u\.vscode\extensions\anthropic.claude-code-2\bin\claude.exe", false),
            (Tool::CodexCli, r"C:\Users\u\.codex\packages\standalone\releases\0.1\bin\codex.exe", true),
            (Tool::CodexCli, r"C:\x\codex-x86_64-pc-windows-msvc.exe", true),
            (Tool::CodexCli, r"C:\x\codex-command-runner.exe", false),
            (Tool::CodexCli, r"C:\Users\u\AppData\Local\OpenAI\Codex\bin\h\codex.exe", false),
            (Tool::CodexCli, r"C:\Users\u\.codex\plugins\.plugin-appserver\codex.exe", false),
            (Tool::CodexCli, r"C:\Program Files\WindowsApps\OpenAI.Codex_1\app\resources\codex.exe", false),
        ] {
            assert_eq!(is_process(tool, image), ours, "{image}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_installations_are_found_and_app_copies_are_not() {
        for (tool, place) in [
            (Tool::ClaudeCode, "home/.local/bin/claude"),
            (Tool::ClaudeCode, "home/.claude/local/claude"),
            (Tool::ClaudeCode, "home/.nvm/versions/node/v22.1.0/bin/claude"),
            (Tool::ClaudeCode, "onpath/claude"),
            (Tool::CodexCli, "home/.codex/packages/standalone/current/bin/codex"),
            (Tool::CodexCli, "home/.npm-global/bin/codex"),
            (Tool::CodexCli, "onpath/codex"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let file = put(dir.path().join(place));
            assert_eq!(find(tool, &places(dir.path())), Some(file), "{place}");
        }
        // ссылка из PATH внутрь программы с окном и старая обёртка — не программы для терминала
        let dir = tempfile::tempdir().unwrap();
        let p = places(dir.path());
        let inside = put(dir.path().join("ChatGPT.app/Contents/Resources/codex-cli/bin/codex"));
        std::fs::create_dir_all(&p.path[0]).unwrap();
        std::os::unix::fs::symlink(&inside, p.path[0].join("codex")).unwrap();
        assert_eq!(find(Tool::CodexCli, &p), None);
        let wrapper = put(dir.path().join(".codex-proxy/bin/codex"));
        assert_eq!(find(Tool::CodexCli, &Places { path: vec![wrapper.parent().unwrap().into()], ..p }), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_process_paths() {
        for (tool, image, ours) in [
            (Tool::ClaudeCode, "/Users/u/.local/share/claude/versions/2.1.0", true),
            (Tool::ClaudeCode, "/opt/homebrew/lib/node_modules/@anthropic-ai/claude-code/bin/claude", true),
            (Tool::ClaudeCode, "/Applications/Claude.app/Contents/MacOS/Claude", false),
            (Tool::ClaudeCode, "/Users/u/Library/Application Support/Claude/claude-code/2.1/claude.app/Contents/MacOS/claude", false),
            (Tool::CodexCli, "/Users/u/.codex/packages/standalone/releases/1/bin/codex", true),
            (Tool::CodexCli, "/x/codex-aarch64-apple-darwin", true),
            (Tool::CodexCli, "/x/codex-code-mode-host", false),
            (Tool::CodexCli, "/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex", false),
        ] {
            assert_eq!(is_process(tool, image), ours, "{image}");
        }
    }

    #[test]
    fn path_lists_give_each_folder_once() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let lists = [["/a", "/B/", "", "/a/"].join(sep), ["/b", "/c"].join(sep)];
        assert_eq!(path_dirs(&lists), ["/a", "/B/", "/c"].map(PathBuf::from));
    }
}

//! Где программы ИИ лежат в macOS: пары «папка, хвост маски» для `places::rules`.

use crate::tools::{self, Tool};
use std::path::{Path, PathBuf};

type Masks = Vec<(PathBuf, String)>;

fn add(m: &mut Masks, base: impl Into<PathBuf>, tail: &str) {
    m.push((base.into(), tail.into()));
}

/// Общие папки: целиком под правило не отдаются.
pub(super) fn shared(dir: &Path, t: &tools::Places) -> bool {
    let support = t.home.join("Library").join("Application Support");
    let common = [t.home.clone(), support, t.home.join("Applications"), "/Applications".into(), "/opt/homebrew".into(), "/usr/local".into()];
    common.iter().any(|c| c.starts_with(dir))
}

/// То, что программа с окном держит вне своего пакета (сам пакет приходит из обнаружения).
pub(super) fn desktop(t: &tools::Places, id: &str) -> Masks {
    let mut m = Masks::new();
    match id {
        "claude" => {
            // собственные копии Claude Code, которые запускает программа с окном
            let support = t.home.join("Library/Application Support/Claude");
            add(&mut m, &support, r"claude-code*\**\claude.app\Contents\MacOS\claude");
            add(&mut m, &support, r"claude-code*\**\claude");
        }
        "chatgpt" => add(&mut m, &t.codex_home, r"plugins\.plugin-appserver\**"),
        _ => {}
    }
    m
}

/// Программа для терминала: (маски exe, маски скриптов node). Та, что запущена в самом терминале, всё равно не
/// замораживается (`safety`): замораживаются запущенные программами и редакторами.
pub(super) fn terminal(t: &tools::Places, tool: Tool) -> (Masks, Masks) {
    let (mut exe, mut script) = (Masks::new(), Masks::new());
    let home = &t.home;
    // папки, в node_modules которых ставят npm и похожие, и глубина под ними
    let npm: [(PathBuf, &str); 6] = [
        ("/opt/homebrew/lib".into(), ""),
        ("/usr/local/lib".into(), ""),
        (home.join(".npm-global/lib"), ""),
        (home.join(".bun/install/global"), ""),
        (home.join("Library/pnpm"), r"**\"),
        (home.join(".volta"), r"**\"),
    ];
    let nvm = home.join(".nvm/versions/node");
    let roots = npm.into_iter().chain([(nvm, r"*\lib\")]);
    match tool {
        Tool::ClaudeCode => {
            // своя установка: exe называется номером версии
            add(&mut exe, home.join(".local/share/claude/versions"), "*");
            add(&mut exe, t.claude_home.join("local"), r"**\claude");
            add(&mut script, t.claude_home.join("local"), r"**\@anthropic-ai\claude-code\cli.js");
            for (root, deep) in roots {
                add(&mut exe, &root, &format!(r"{deep}node_modules\@anthropic-ai\**\claude"));
                add(&mut script, &root, &format!(r"{deep}node_modules\@anthropic-ai\claude-code\cli.js"));
            }
            // расширения редакторов: замораживается Claude Code, сам редактор работает
            for editor in [".vscode", ".vscode-insiders", ".cursor"] {
                add(&mut exe, home.join(editor).join("extensions"), r"anthropic.claude-code-*\**\claude");
            }
        }
        Tool::CodexCli => {
            add(&mut exe, &t.codex_home, r"packages\**\codex");
            add(&mut exe, &t.codex_home, r"packages\**\codex-*-apple-darwin");
            if let Some(dir) = &t.codex_install {
                add(&mut exe, dir, "codex");
            }
            for prefix in ["/opt/homebrew/Caskroom/codex", "/usr/local/Caskroom/codex"] {
                add(&mut exe, prefix, r"**\codex*");
            }
            for (root, deep) in roots {
                add(&mut exe, &root, &format!(r"{deep}node_modules\@openai\**\codex"));
                add(&mut script, &root, &format!(r"{deep}node_modules\@openai\codex\bin\codex.js"));
            }
        }
    }
    (exe, script)
}

#[cfg(test)]
mod tests {
    use super::super::places::{rules, Places};
    use super::super::rules::Judge;
    use std::path::Path;

    fn places(root: &Path) -> Places {
        let home = root.join("home");
        let tools = crate::tools::Places {
            local: root.join("local"),
            roaming: root.join("roaming"),
            program_files: root.join("pf"),
            codex_home: home.join(".codex"),
            claude_home: home.join(".claude"),
            codex_install: None,
            path: vec![],
            home: home.clone(),
        };
        let installed = vec![("claude".into(), root.join("apps/Claude.app")), ("cursor".into(), home.clone())];
        Places { tools, installed }
    }

    #[test]
    fn mac_layouts_are_recognised_and_common_folders_are_not() {
        let d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(d.path()).unwrap();
        let rules = rules(&places(&root), &["claude", "chatgpt", "cursor"], vec![]);
        let judge = Judge::new(&rules, "/System");
        let at = |tail: &str| root.join(tail).to_string_lossy().into_owned();
        let product = |image: &str| judge.own(image, None).map(|i| rules.products[i].name.clone());
        assert_eq!(product(&at("apps/Claude.app/Contents/MacOS/Claude")).as_deref(), Some("Claude"));
        assert_eq!(product(&at("home/Library/Application Support/Claude/claude-code/2.1/claude.app/Contents/MacOS/claude")).as_deref(), Some("Claude"));
        assert_eq!(product(&at("home/.local/share/claude/versions/2.1.0")).as_deref(), Some("Claude Code"));
        assert_eq!(product("/opt/homebrew/lib/node_modules/@openai/codex/vendor/aarch64-apple-darwin/codex/codex").as_deref(), Some("Codex CLI"));
        // домашняя папка не отдаётся под правило, даже если её назвали папкой программы
        assert_eq!(product(&at("home/dev/tool")), None);
        let script = "/opt/homebrew/lib/node_modules/@anthropic-ai/claude-code/cli.js";
        assert!(judge.own("/opt/homebrew/bin/node", Some(&format!("\"node\" \"{script}\""))).is_some());
        assert!(judge.own("/opt/homebrew/bin/node", Some("\"node\" \"/x/server.js\"")).is_none());
    }
}

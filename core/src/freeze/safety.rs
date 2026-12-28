//! Жёсткие запреты на сигналы в macOS: чистые функции над списком процессов, проверяются на выдуманных таблицах.
//! Действуют поверх правил заморозки: ни одно правило их не отменяет.

use super::rules::{forbidden_image, normal};
use std::collections::{HashMap, HashSet};

/// Процесс, как его видит macOS.
#[derive(Clone, Debug, Default)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    /// Действующий и настоящий пользователь.
    pub uid: u32,
    pub ruid: u32,
    /// FILETIME запуска: вместе с номером называет один процесс.
    pub created: i64,
    /// Полный путь exe; пусто, если система его не отдала.
    pub image: String,
    /// Есть управляющий терминал.
    pub tty: bool,
    pub traced: bool,
    /// Уже остановлен сигналом.
    pub stopped: bool,
}

/// Почему процессу нельзя слать SIGSTOP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Сама AIRoute, её сторож, их предки и соседи предков по пакету программы.
    Protected,
    OtherUser,
    /// Часть системы, оболочка, терминал, браузер, редактор или путь неизвестен.
    System,
    /// Работает в терминале: его запросы не пропускает релей, а SIGSTOP отнял бы у него терминал.
    Terminal,
    Debugged,
    /// Остановил кто-то другой: что остановили не мы, то мы и не продолжаем.
    AlreadyStopped,
}

/// Самый внешний пакет `.app`, внутри которого лежит exe.
fn bundle(image: &str) -> Option<String> {
    let image = normal(image);
    let at = image.find(".app\\")?;
    Some(image[..at + ".app\\".len()].to_string())
}

/// Что защищено: собственный процесс с предками (среди них — сеанс Claude Code, из которого запустили) и всё,
/// что лежит в одном пакете программы с любым из предков.
#[derive(Clone, Debug, Default)]
pub struct Shield {
    pids: HashSet<u32>,
    bundles: Vec<String>,
}

impl Shield {
    /// `roots` — кого беречь вместе с предками: свой номер, номер программы.
    pub fn new(roots: &[u32], lookup: impl Fn(u32) -> Option<Proc>) -> Shield {
        let mut shield = Shield::default();
        for &root in roots {
            let mut pid = root;
            // ограничение — на случай круга в цепочке родителей
            for _ in 0..64 {
                if pid <= 1 || !shield.pids.insert(pid) {
                    break;
                }
                let Some(p) = lookup(pid) else { break };
                if let Some(b) = bundle(&p.image).filter(|b| !shield.bundles.contains(b)) {
                    shield.bundles.push(b);
                }
                pid = p.parent;
            }
        }
        shield
    }

    pub fn covers(&self, p: &Proc) -> bool {
        if p.pid <= 1 || self.pids.contains(&p.pid) {
            return true;
        }
        let image = normal(&p.image);
        self.bundles.iter().any(|b| image.starts_with(b.as_str()))
    }

    pub fn has(&self, pid: u32) -> bool {
        self.pids.contains(&pid)
    }
}

/// Есть ли терминал у процесса или у кого-то из его предков. Защищённые предки не в счёт: терминал,
/// из которого запущена сама AIRoute, не делает «терминальными» всех её соседей по дереву.
pub fn terminal_bound(p: &Proc, shield: &Shield, lookup: impl Fn(u32) -> Option<Proc>) -> bool {
    if p.tty {
        return true;
    }
    let mut pid = p.parent;
    for _ in 0..64 {
        if pid <= 1 || shield.has(pid) {
            break;
        }
        let Some(parent) = lookup(pid) else { break };
        if parent.tty {
            return true;
        }
        pid = parent.parent;
    }
    false
}

/// Можно ли остановить процесс. `uid` — пользователь AIRoute.
pub fn check(p: &Proc, uid: u32, shield: &Shield, lookup: impl Fn(u32) -> Option<Proc>) -> Result<(), Why> {
    if shield.covers(p) {
        Err(Why::Protected)
    } else if p.uid != uid || p.ruid != uid {
        Err(Why::OtherUser)
    } else if forbidden_image(&normal(&p.image)) {
        Err(Why::System)
    } else if p.traced {
        Err(Why::Debugged)
    } else if p.stopped {
        Err(Why::AlreadyStopped)
    } else if terminal_bound(p, shield, lookup) {
        Err(Why::Terminal)
    } else {
        Ok(())
    }
}

/// Поиск по готовой таблице.
pub fn lookup_in(table: &[Proc]) -> impl Fn(u32) -> Option<Proc> + '_ {
    let by_pid: HashMap<u32, &Proc> = table.iter().map(|p| (p.pid, p)).collect();
    move |pid| by_pid.get(&pid).map(|&p| p.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: u32 = 501;

    fn p(pid: u32, parent: u32, image: &str) -> Proc {
        Proc { pid, parent, uid: ME, ruid: ME, created: i64::from(pid), image: image.into(), ..Proc::default() }
    }

    /// Claude Code внутри Claude, из него — оболочка, cargo и сторож; рядом посторонние программы.
    fn table() -> Vec<Proc> {
        vec![
            Proc { uid: 0, ruid: 0, ..p(1, 0, "/sbin/launchd") },
            p(10, 1, "/Applications/Claude.app/Contents/MacOS/Claude"),
            p(11, 10, "/Applications/Claude.app/Contents/Helpers/disclaimer"),
            p(12, 11, "/Users/u/Library/Application Support/Claude/claude-code/2/claude.app/Contents/MacOS/claude"),
            p(13, 12, "/bin/zsh"),
            p(14, 13, "/Users/u/dev/airoute/target/debug/airoute"),
            p(15, 14, "/Users/u/dev/airoute/target/debug/airoute-guard"),
            p(20, 10, "/Applications/Claude.app/Contents/Frameworks/Claude Helper.app/Contents/MacOS/Claude Helper"),
            p(21, 1, "/Users/u/Library/Application Support/Claude/claude-code/2/claude.app/Contents/MacOS/claude"),
            p(30, 1, "/Applications/ChatGPT.app/Contents/MacOS/ChatGPT"),
        ]
    }

    fn verdict(table: &[Proc], pid: u32) -> Result<(), Why> {
        let shield = Shield::new(&[15], lookup_in(table));
        let target = table.iter().find(|p| p.pid == pid).unwrap();
        check(target, ME, &shield, lookup_in(table))
    }

    #[test]
    fn self_ancestors_and_their_bundles_are_never_stopped() {
        let t = table();
        // launchd, сторож, программа, оболочка, сеанс Claude Code и все его предки
        for pid in [1, 10, 11, 12, 13, 14, 15] {
            assert_eq!(verdict(&t, pid), Err(Why::Protected), "{pid}");
        }
        // помощник из пакета Claude, в котором идёт сеанс, и второй Claude Code из того же пакета
        for pid in [20, 21] {
            assert_eq!(verdict(&t, pid), Err(Why::Protected), "{pid}");
        }
        assert_eq!(verdict(&t, 30), Ok(()), "посторонняя программа под правилом останавливается");
    }

    #[test]
    fn a_parent_cycle_does_not_hang() {
        let t = vec![p(5, 6, "/x/a"), p(6, 5, "/x/b")];
        let shield = Shield::new(&[5], lookup_in(&t));
        assert!(shield.has(5) && shield.has(6));
    }

    #[test]
    fn system_shells_terminals_browsers_and_airoute_are_refused() {
        for image in [
            "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder",
            "/usr/libexec/secd",
            "/usr/bin/python3",
            "/bin/bash",
            "/sbin/mount",
            "/Library/Apple/System/Library/x",
            "/System/Cryptexes/App/System/Applications/Safari.app/Contents/MacOS/Safari",
            "/opt/homebrew/bin/fish",
            "/opt/homebrew/bin/tmux",
            "/Applications/iTerm.app/Contents/MacOS/iTerm2",
            "/Applications/Ghostty.app/Contents/MacOS/ghostty",
            "/Applications/Warp.app/Contents/MacOS/stable",
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper (Plugin).app/Contents/MacOS/Code Helper (Plugin)",
            "/Applications/AIRoute.app/Contents/MacOS/airoute",
            "/opt/x/sing-box",
            "",
        ] {
            let t = vec![p(40, 1, image)];
            assert_eq!(verdict(&t, 40), Err(Why::System), "{image}");
        }
        // в /usr/local ставят npm и Homebrew на Intel: это не часть системы
        let t = vec![p(40, 1, "/usr/local/lib/node_modules/@openai/codex/vendor/codex")];
        assert_eq!(verdict(&t, 40), Ok(()));
    }

    #[test]
    fn other_users_debugged_and_already_stopped_are_refused() {
        let base = p(40, 1, "/Applications/ChatGPT.app/Contents/MacOS/ChatGPT");
        for (proc_, why) in [
            (Proc { uid: 0, ..base.clone() }, Why::OtherUser),
            (Proc { ruid: 0, ..base.clone() }, Why::OtherUser),
            (Proc { traced: true, ..base.clone() }, Why::Debugged),
            (Proc { stopped: true, ..base.clone() }, Why::AlreadyStopped),
        ] {
            assert_eq!(verdict(&[proc_], 40), Err(why));
        }
    }

    #[test]
    fn a_terminal_program_and_everything_it_started_are_left_running() {
        let t = vec![
            Proc { tty: true, ..p(50, 1, "/bin/zsh") },
            Proc { tty: true, ..p(51, 50, "/Users/u/.local/share/claude/versions/2.0.0") },
            p(52, 51, "/Users/u/.local/share/claude/versions/2.0.0"),
            p(53, 1, "/Users/u/.local/share/claude/versions/2.0.0"),
        ];
        assert_eq!(verdict(&t, 51), Err(Why::Terminal));
        assert_eq!(verdict(&t, 52), Err(Why::Terminal), "без своего терминала, но под терминальной");
        assert_eq!(verdict(&t, 53), Ok(()), "запущенная программой или редактором терминала не имеет");
    }

    /// Терминал, из которого запущена сама AIRoute, не распространяется на соседей.
    #[test]
    fn a_terminal_of_a_protected_ancestor_does_not_spread() {
        let t = vec![Proc { tty: true, ..p(60, 1, "/bin/zsh") }, p(61, 60, "/x/airoute-guard"), p(62, 60, "/x/dummy")];
        let shield = Shield::new(&[61], lookup_in(&t));
        assert_eq!(check(&t[2], ME, &shield, lookup_in(&t)), Ok(()));
    }
}

use airoute_backend::demo::{system_clock, DemoBackend};
use airoute_backend::protocol::{read_lines, serve, Outbox};
use std::io::BufReader;

const USAGE: &str = "usage: airoute-backend [--demo | release]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["--demo"] => demo(),
        #[cfg(unix)]
        [] => real::run(),
        #[cfg(unix)]
        ["release"] => real::release(),
        #[cfg(unix)]
        ["guard"] => real::guard(),
        _ => {
            eprintln!("{USAGE}");
            2
        }
    };
    std::process::exit(code);
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime")
}

fn demo() -> i32 {
    let (out, writer) = Outbox::new(std::io::stdout());
    let rt = runtime();
    rt.block_on(async {
        let backend = DemoBackend::new(out.clone(), system_clock, 100);
        let lines = read_lines(BufReader::new(std::io::stdin()));
        serve(backend, out.clone(), lines, std::future::pending()).await;
    });
    out.close();
    let _ = writer.join();
    0
}

#[cfg(unix)]
mod real {
    use super::runtime;
    use airoute_backend::protocol::{read_lines, serve, Outbox};
    use airoute_backend::real::{instance_lock, release_system, App};
    use serde_json::json;
    use std::io::BufReader;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tokio::signal::unix::{signal, SignalKind};

    /// The watchdog outlives signals long enough to give the settings back at logout.
    pub fn guard() -> i32 {
        static SIGNALLED: Mutex<Option<Instant>> = Mutex::new(None);
        let rt = runtime();
        let _rt = rt.enter();
        for kind in [SignalKind::terminate(), SignalKind::interrupt(), SignalKind::hangup()] {
            let Ok(mut arrived) = signal(kind) else { continue };
            rt.spawn(async move {
                while arrived.recv().await.is_some() {
                    *airoute_core::lock(&SIGNALLED) = Some(Instant::now());
                }
            });
        }
        airoute_backend::real::guard::run(&SIGNALLED);
        0
    }

    pub fn release() -> i32 {
        let left = release_system();
        left.iter().for_each(|line| eprintln!("{line}"));
        i32::from(!left.is_empty())
    }

    pub fn run() -> i32 {
        // inherited values may be stale; AIRoute looks these folders up itself every time
        for name in ["CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
            std::env::remove_var(name);
        }
        let (out, writer) = Outbox::new(std::io::stdout());
        let code = run_locked(&out);
        out.close();
        let _ = writer.join();
        code
    }

    fn run_locked(out: &std::sync::Arc<Outbox>) -> i32 {
        let Some(_lock) = instance_lock(Duration::from_secs(5)) else {
            out.announce("fatal", json!({ "code": "already_running", "message": "AIRoute уже запущена." }));
            return 3;
        };
        let rt = runtime();
        let code = rt.block_on(async {
            // before anything is changed: a signal from now on must lead to an orderly shutdown
            let (Ok(mut term), Ok(mut int), Ok(mut hup)) =
                (signal(SignalKind::terminate()), signal(SignalKind::interrupt()), signal(SignalKind::hangup()))
            else {
                eprintln!("signal handlers were not installed");
                return 1;
            };
            let app = match App::new(out.clone()).and_then(|app| app.start().map(|()| app)) {
                Ok(app) => app,
                Err(e) => {
                    let message = format!("{e}\n\nAIRoute ничего не меняла. Запустите её ещё раз чуть позже.");
                    out.announce("fatal", json!({ "code": "config_unreadable", "message": message }));
                    return 1;
                }
            };
            let asked = app.quit.clone();
            let quit = async move {
                tokio::select! {
                    _ = term.recv() => {}
                    _ = int.recv() => {}
                    _ = hup.recv() => {}
                    () = asked.notified() => {}
                }
            };
            serve(app, out.clone(), read_lines(BufReader::new(std::io::stdin())), quit).await;
            0
        });
        // background threads never end by themselves
        rt.shutdown_timeout(Duration::from_secs(1));
        code
    }
}

//! AIRoute 2: окно, трей, релей, проверки и уведомления.

mod background;
mod commands;
mod diag;
mod lifecycle;
mod link_host;
mod options;
mod pac_guard;
mod pipeline;
mod queue;
mod relay_host;
mod state;
mod tray;
mod updater;
mod view;
mod window;

use airoute_core::config::Config;
use diag::{error_box, log_message, startup_log};
use state::{load, AppState};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

pub use diag::install_crash_guard;
pub use lifecycle::release_system;

pub fn run() {
    let hidden = std::env::args().any(|a| a == "--hidden");
    startup_log(if hidden { "режим: в трее без окна" } else { "режим: с окном" });
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            startup_log("второй запуск: показываю окно уже работающей копии");
            window::show_main_window(app)
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .manage(AppState::new(relay_host::find_singbox()))
        // Claude Code или Codex могли поставить без AIRoute, пока окно было в стороне
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::Focused(true) => commands::tools::on_focus(window.app_handle()),
            // вход на свой сервер вместе с паролем не переживает закрытое окно
            tauri::WindowEvent::CloseRequested { .. } if window.label() == "main" => commands::server::on_window_closed(),
            _ => {}
        })
        .setup(move |app| {
            setup(app.handle(), hidden)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::settings::get_state,
            commands::proxies::parse_proxy_cmd,
            commands::proxies::add_proxy,
            commands::proxies::update_proxy,
            commands::proxies::remove_proxy,
            commands::proxies::set_active,
            commands::proxies::move_proxy,
            commands::proxies::ping_proxy,
            commands::reputation::get_reputation,
            commands::reputation::check_reputation,
            commands::reputation::set_reputation_key,
            commands::reputation::open_reputation_page,
            commands::settings::set_option,
            commands::settings::set_extra_domains,
            commands::settings::turn_off,
            commands::settings::open_log,
            commands::settings::open_dir,
            commands::settings::export_settings,
            commands::settings::import_settings,
            commands::settings::route_of,
            commands::diag::run_checks,
            commands::diag::run_speed,
            commands::diag::get_stats,
            commands::diag::reset_stats,
            commands::diag::get_latency,
            commands::diag::ui_ready,
            commands::diag::ui_error,
            commands::link::retry_link,
            commands::link::release_frozen,
            commands::link::get_events,
            commands::apps::restart_app,
            commands::apps::close_apps,
            commands::apps::launch_app,
            commands::apps::get_app_icons,
            commands::apps::get_installed_apps,
            commands::tools::install_tool,
            commands::tools::cancel_install,
            commands::tools::app_offers,
            commands::tools::open_download_page,
            commands::server::server_connect,
            commands::server::server_new_password,
            commands::server::server_install,
            commands::server::server_check,
            commands::server::server_remove,
            commands::server::server_forget,
            commands::server::server_cancel,
            updater::check_update,
            updater::install_update,
            window::toggle_mini,
            window::show_main,
        ])
        .build(tauri::generate_context!());
    let app = match app {
        Ok(a) => a,
        Err(e) => {
            startup_log(&format!("Tauri не запустился: {e}"));
            error_box(
                "AIRoute не запустился",
                &format!("{e}\n\nЕсли речь о WebView2 — установите Microsoft Edge WebView2 Runtime с сайта Microsoft.\nЖурнал: {}", diag::startup_log_path()),
            );
            return;
        }
    };
    app.run(|app, ev| match ev {
        tauri::RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(), // окно закрыли — остаёмся в трее
        ev if lifecycle::closes(&ev) => {
            lifecycle::shutdown(app);
        }
        _ => {}
    });
}

/// Порядок запуска: релей, окно, трей, фоновые задачи. Строки «этап N» в startup.log показывают, где он остановился.
fn setup(app: &AppHandle, hidden: bool) -> tauri::Result<()> {
    startup_log("этап 1: плагины созданы, читаю настройки");
    // испорченный файл заменяется здесь; если он просто не читается, выходим, не тронув ни его, ни настройки Windows
    let (repaired, c) = Config::recover().and_then(|said| load().map(|c| (said, c))).unwrap_or_else(|e| {
        startup_log(&format!("настройки не читаются: {e}"));
        error_box("AIRoute", &format!("{e}\n\nAIRoute ничего не меняла и сейчас закроется. Запустите её ещё раз чуть позже."));
        // не app.exit: обычный выход вернул бы настройки Windows, а сервисы ИИ пошли бы напрямую
        std::process::exit(1)
    });
    let singbox = &app.state::<AppState>().singbox;
    singbox.set_log(Arc::new(log_message));
    singbox.cleanup_stale();
    // релей и системные настройки — в отдельном потоке и до окна: WebView2 создаётся секунду-две, а программам прокси нужен сразу
    relay_host::start_in_background(app.clone(), c.relay_port);
    if let Some(said) = repaired {
        startup_log(&said);
        // окно сообщения не должно задерживать ни релей, ни трей
        std::thread::spawn(move || error_box("AIRoute", &said));
    }
    window::watch_events(app);
    // значок в трее — до окна: он появляется сразу, а WebView2 создаётся ощутимое время
    startup_log("этап 3: трей");
    if let Err(e) = tray::build_tray(app, &c) {
        startup_log(&format!("трей не создан: {e}"));
    }
    background::start_background(app);
    // при запуске вместе с Windows окна нет совсем: WebView2 появится, когда его откроют
    if !hidden {
        startup_log("этап 4: создаю окно");
        if let Err(e) = window::open_main(app) {
            startup_log(&format!("главное окно не создано: {e}"));
            lifecycle::shutdown(app);
            return Err(e);
        }
    }
    startup_log("запуск завершён");
    Ok(())
}

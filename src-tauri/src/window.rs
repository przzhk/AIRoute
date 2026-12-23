//! Окна: главное и мини. Прячутся и показываются только здесь, чтобы WebView2 знал, видят ли страницу.

use crate::commands::diag::UI_READY;
use crate::diag::{error_box, startup_log, startup_log_path};
use crate::state::lock;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder, WindowEvent};

const MAIN: &str = "main";
const MINI: &str = "mini";

/// window.hide() прячет только окно: страница считает себя видимой, продолжает рисоваться и опрашивать программу.
/// IsVisible это прекращает; перед показом его обязательно вернуть, иначе окно будет пустым.
fn set_rendering(w: &WebviewWindow, visible: bool) {
    #[cfg(windows)]
    let _ = w.with_webview(move |webview| {
        // вызывается в потоке окна, которому и принадлежит контроллер WebView2
        let _ = unsafe { webview.controller().SetIsVisible(visible) };
    });
    #[cfg(not(windows))]
    let _ = (w, visible);
}

/// Только в главном потоке: между «рисовать» и «показать» не должна вклиниться pause_if_hidden.
fn show(w: &WebviewWindow) {
    set_rendering(w, true);
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
}

pub(crate) fn hide(w: &WebviewWindow) {
    let _ = w.hide();
    set_rendering(w, false);
}

/// Страница загрузилась и нарисована один раз. Если окно не показано, дальше рисовать незачем.
pub(crate) fn pause_if_hidden(w: &WebviewWindow) {
    if !w.is_visible().unwrap_or(true) {
        set_rendering(w, false);
    }
}

pub(crate) fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        show(&w);
    }
}

/// Создать окно, описанное в tauri.conf.json. Там оба окна с "create": false, чтобы программа сама выбирала, когда их создавать.
fn create(app: &AppHandle, label: &str, focused: bool) -> tauri::Result<WebviewWindow> {
    let config = app.config().app.windows.iter().find(|w| w.label == label).ok_or(tauri::Error::WindowNotFound)?;
    WebviewWindowBuilder::from_config(app, config)?.focused(focused).build()
}

/// Главное окно при запуске: создать, показать (если запуск не в трей) и научить прятаться вместо закрытия.
pub(crate) fn open_main(app: &AppHandle, hidden: bool) -> tauri::Result<()> {
    let w = create(app, MAIN, true)?;
    if !hidden {
        let _ = w.center();
        show(&w);
    }
    hide_instead_of_closing(&w, false);
    if std::env::args().any(|a| a == "--devtools") {
        w.open_devtools();
    }
    Ok(())
}

fn hide_instead_of_closing(w: &WebviewWindow, also_on_blur: bool) {
    let window = w.clone();
    w.on_window_event(move |ev| match ev {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            hide(&window);
        }
        WindowEvent::Focused(false) if also_on_blur => hide(&window),
        _ => {}
    });
}

/// Мини-окно, создавая его при первой надобности. Вызывать только из обычного потока:
/// создание окна внутри синхронной команды или обработчика трея в Windows зависает.
fn ensure_mini(app: &AppHandle) -> Option<WebviewWindow> {
    static CREATING: Mutex<()> = Mutex::new(());
    let _one_at_a_time = lock(&CREATING);
    if let Some(w) = app.get_webview_window(MINI) {
        return Some(w);
    }
    // без фокуса: окно создаётся скрытым, пока пользователь работает в главном
    match create(app, MINI, false) {
        Ok(w) => {
            hide_instead_of_closing(&w, true);
            Some(w)
        }
        Err(e) => {
            startup_log(&format!("мини-окно не создано: {e}"));
            None
        }
    }
}

/// Мини-окно не создаётся вместе с главным: так первое окно появляется раньше.
pub(crate) fn create_mini_in_background(app: AppHandle) {
    std::thread::spawn(move || ensure_mini(&app));
}

/// Запас на случай, когда главный интерфейс так и не сообщит о загрузке.
pub(crate) fn create_mini_later(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        ensure_mini(&app);
    });
}

/// Показать или спрятать мини-окно в правом нижнем углу.
pub(crate) fn toggle_mini_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MINI) {
        return toggle(&w);
    }
    // пользователь оказался быстрее фонового создания
    let app = app.clone();
    std::thread::spawn(move || {
        if let Some(w) = ensure_mini(&app) {
            let _ = app.run_on_main_thread(move || toggle(&w));
        }
    });
}

fn toggle(w: &WebviewWindow) {
    if w.is_visible().unwrap_or(false) {
        return hide(w);
    }
    if let Ok(Some(m)) = w.primary_monitor() {
        let wa = m.work_area();
        let sz = w.outer_size().unwrap_or(tauri::PhysicalSize::new(340, 236));
        let x = wa.position.x + wa.size.width as i32 - sz.width as i32 - 16;
        let y = wa.position.y + wa.size.height as i32 - sz.height as i32 - 16;
        let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    }
    show(w);
}

/// Если интерфейс так и не загрузился — сказать об этом, а не показывать пустое окно.
pub(crate) fn watch_ui(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(15));
        if UI_READY.load(Ordering::SeqCst) {
            return;
        }
        startup_log("интерфейс не загрузился за 15 секунд");
        error_box(
            "AIRoute",
            &format!(
                "Окно открылось, но интерфейс не загрузился.\nЧаще всего это из-за Microsoft Edge WebView2: установите или обновите его с сайта Microsoft и запустите AIRoute снова.\n\nЖурнал: {}",
                startup_log_path()
            ),
        );
        let owner = app.clone();
        let _ = app.run_on_main_thread(move || show_main_window(&owner));
    });
}

#[tauri::command]
pub(crate) fn toggle_mini(app: AppHandle) {
    toggle_mini_window(&app);
}

#[tauri::command]
pub(crate) fn show_main(app: AppHandle) {
    show_main_window(&app);
}

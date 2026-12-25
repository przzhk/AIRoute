//! Окна: главное и мини. Создаются, когда их впервые просят, прячутся и показываются только здесь, чтобы
//! WebView2 знал, видят ли страницу. Долго скрытое окно убирается из памяти и потом создаётся заново.

mod place;
mod policy;

use crate::commands::diag::UI_READY;
use crate::diag::{error_box, startup_log, startup_log_path};
use crate::state::{load, lock};
use place::Memory;
use policy::{Holding, Page, Show, SHOW_ANYWAY, UNLOAD_AFTER, UNLOAD_RETRY};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Listener, Manager, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Main,
    Mini,
}

/// Что известно об окне, пока его самого, возможно, нет.
struct Slot {
    page: Page,
    /// Как окно стояло, когда его убрали из памяти.
    memory: Memory,
    /// То же для только что созданного окна: применяется перед первым показом.
    restore: Option<Memory>,
    /// Окно создано, когда настройки ещё не проходили.
    wizard: bool,
}

impl Slot {
    const NEW: Slot = Slot { page: Page::NEW, memory: Memory::NEW, restore: None, wizard: false };
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Main => "main",
            Kind::Mini => "mini",
        }
    }

    fn of(label: &str) -> Option<Kind> {
        [Kind::Main, Kind::Mini].into_iter().find(|k| k.label() == label)
    }

    fn slot(self) -> &'static Mutex<Slot> {
        static MAIN: Mutex<Slot> = Mutex::new(Slot::NEW);
        static MINI: Mutex<Slot> = Mutex::new(Slot::NEW);
        match self {
            Kind::Main => &MAIN,
            Kind::Mini => &MINI,
        }
    }
}

/// Сколько дел сейчас не дают убрать окна.
static HOLDS: AtomicUsize = AtomicUsize::new(0);

/// Пока это живо, скрытые окна остаются в памяти: страница ждёт конца долгой команды.
pub(crate) struct Hold(());

pub(crate) fn hold() -> Hold {
    HOLDS.fetch_add(1, Ordering::SeqCst);
    Hold(())
}

impl Drop for Hold {
    fn drop(&mut self) {
        HOLDS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Последнее найденное обновление: программа сообщает о нём раз в 6 часов, а окно могли открыть позже.
static UPDATE: Mutex<Option<serde_json::Value>> = Mutex::new(None);

/// Один раз при запуске: запоминать то, что новое окно должно узнать или показать.
pub(crate) fn watch_events(app: &AppHandle) {
    app.listen_any("update", |event| {
        if let Ok(update) = serde_json::from_str(event.payload()) {
            *lock(&UPDATE) = Some(update);
        }
    });
    let owner = app.clone();
    app.listen_any("state", move |event| follow_theme(&owner, event.payload()));
}

fn resend_update(app: &AppHandle) {
    let Some(update) = lock(&UPDATE).clone() else { return };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // подписка страницы оформляется отдельным сообщением и может прийти чуть позже «готово»
        tokio::time::sleep(Duration::from_secs(1)).await;
        let _ = app.emit("update", update);
    });
}

/// Выбранная тема окна; «как в Windows» — None.
fn chosen(theme: &str) -> Option<Theme> {
    match theme {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

/// Страница берёт тему из prefers-color-scheme до того, как получит настройки: при смене темы WebView2 должен узнать
/// новую, иначе «как в Windows» останется прежней принудительной.
fn follow_theme(app: &AppHandle, state: &str) {
    #[derive(serde::Deserialize)]
    struct Told {
        theme: String,
    }
    static LAST: Mutex<String> = Mutex::new(String::new());
    let Ok(Told { theme }) = serde_json::from_str(state) else { return };
    if std::mem::replace(&mut *lock(&LAST), theme.clone()) == theme {
        return;
    }
    for window in app.webview_windows().into_values() {
        set_color_scheme(&window, chosen(&theme));
    }
}

fn set_color_scheme(w: &WebviewWindow, theme: Option<Theme>) {
    #[cfg(windows)]
    let _ = w.with_webview(move |webview| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_13, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
        };
        let scheme = match theme {
            Some(Theme::Light) => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
            Some(_) => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
            None => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
        };
        if let Ok(profile) = core::<ICoreWebView2_13>(&webview).and_then(|core| unsafe { core.Profile() }) {
            let _ = unsafe { profile.SetPreferredColorScheme(scheme) };
        }
    });
    #[cfg(not(windows))]
    let _ = (w, theme);
}

/// Нужная версия интерфейса WebView2 этого окна; на старом WebView2 её может не быть.
#[cfg(windows)]
fn core<T: windows_core::Interface>(webview: &tauri::webview::PlatformWebview) -> windows_core::Result<T> {
    use windows_core::Interface;
    // вызывается в потоке окна, которому и принадлежит WebView2
    unsafe { webview.controller().CoreWebView2() }?.cast()
}

/// window.hide() прячет только окно: страница считает себя видимой, продолжает рисоваться и опрашивать программу.
/// IsVisible это прекращает; перед показом его обязательно вернуть, иначе окно будет пустым.
/// Заодно скрытой странице велено держать в памяти поменьше: это отменяется вместе с показом.
fn set_rendering(w: &WebviewWindow, visible: bool) {
    #[cfg(windows)]
    let _ = w.with_webview(move |webview| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL};
        // вызывается в потоке окна, которому и принадлежит контроллер WebView2
        let _ = unsafe { webview.controller().SetIsVisible(visible) };
        let level = if visible { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW };
        if let Ok(core) = core::<ICoreWebView2_19>(&webview) {
            let _ = unsafe { core.SetMemoryUsageTargetLevel(level) };
        }
    });
    #[cfg(not(windows))]
    let _ = (w, visible);
}

/// Создать окно из tauri.conf.json (там оба окна с "create": false). Не из обработчика событий или синхронной
/// команды: в Windows создание окна внутри них зависает.
fn build(app: &AppHandle, kind: Kind) -> tauri::Result<()> {
    let started = Instant::now();
    // только что убранное окно числится за Tauri, пока главный поток не разберёт его закрытие
    while app.get_webview_window(kind.label()).is_some() && started.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
    let c = load().unwrap_or_default();
    let mut config = app.config().app.windows.iter().find(|w| w.label == kind.label()).cloned().ok_or(tauri::Error::WindowNotFound)?;
    {
        let mut slot = lock(kind.slot());
        if let (Kind::Main, Some(section)) = (kind, &slot.memory.section) {
            config.url = WebviewUrl::App(format!("index.html#{section}").into());
        }
        slot.restore = Some(slot.memory.clone());
        slot.wizard = kind == Kind::Main && !c.setup_done && c.proxies.is_empty();
    }
    // окно создаётся скрытым и появляется уже нарисованным (page_ready)
    let w = WebviewWindowBuilder::from_config(app, &config)?.focused(kind == Kind::Main).theme(chosen(&c.theme)).build()?;
    hide_instead_of_closing(&w, kind == Kind::Mini);
    if kind == Kind::Main {
        if std::env::args().any(|a| a == "--devtools") {
            w.open_devtools();
        }
        static WATCH: Once = Once::new();
        if !UI_READY.load(Ordering::SeqCst) {
            WATCH.call_once(|| watch_ui(app.clone()));
        }
    }
    show_anyway(app.clone(), kind);
    startup_log(&format!("окно {} создано за {} мс", kind.label(), started.elapsed().as_millis()));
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

/// Главное окно не создалось при запуске программы.
pub(crate) fn main_failed(error: &str) {
    creation_failed(Kind::Main, &error);
}

fn creation_failed(kind: Kind, error: &dyn std::fmt::Display) {
    lock(kind.slot()).page.gone();
    startup_log(&format!("окно {} не создано: {error}", kind.label()));
    if kind == Kind::Main {
        error_box("AIRoute", &format!("Не удалось открыть окно: {error}\n\nЗащита и значок в трее продолжают работать.\nЖурнал: {}", startup_log_path()));
    }
}

/// Показать окно, а если его нет — сначала создать. Только в главном потоке.
fn request_show(app: &AppHandle, kind: Kind) {
    let action = lock(kind.slot()).page.want_show();
    match action {
        Show::Wait => {}
        Show::Now => match app.get_webview_window(kind.label()) {
            Some(w) => present(&w, kind),
            // окно исчезло не по нашей воле: создать заново
            None => {
                lock(kind.slot()).page.gone();
                request_show(app, kind);
            }
        },
        Show::Create => {
            let app = app.clone();
            std::thread::spawn(move || {
                if let Err(e) = build(&app, kind) {
                    creation_failed(kind, &e);
                }
            });
        }
    }
}

/// Только в главном потоке: между «рисовать» и «показать» не должно вклиниться ничего другого.
fn present(w: &WebviewWindow, kind: Kind) {
    set_rendering(w, true);
    match kind {
        Kind::Mini => dock_bottom_right(w),
        Kind::Main => {
            let memory = lock(kind.slot()).restore.take();
            if let Some(memory) = memory {
                place::apply(w, &memory);
            }
        }
    }
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
}

fn dock_bottom_right(w: &WebviewWindow) {
    if let Ok(Some(m)) = w.primary_monitor() {
        let wa = m.work_area();
        let sz = w.outer_size().unwrap_or(tauri::PhysicalSize::new(340, 236));
        let x = wa.position.x + wa.size.width as i32 - sz.width as i32 - 16;
        let y = wa.position.y + wa.size.height as i32 - sz.height as i32 - 16;
        let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    }
}

/// Страница сообщила, что нарисована. Показать окно, если его ждут; иначе дальше не рисовать. Только в главном потоке.
pub(crate) fn page_ready(w: &WebviewWindow) {
    let Some(kind) = Kind::of(w.label()) else { return };
    let show = lock(kind.slot()).page.ready();
    if show {
        present(w, kind);
    } else if !w.is_visible().unwrap_or(true) {
        set_rendering(w, false);
    }
    if kind == Kind::Main {
        resend_update(w.app_handle());
    }
}

fn show_anyway(app: AppHandle, kind: Kind) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SHOW_ANYWAY).await;
        let owner = app.clone();
        let _ = app.run_on_main_thread(move || {
            // не готова, но ждут: пустое окно лучше, чем щелчок без ответа
            if !lock(kind.slot()).page.show_pending() {
                return;
            }
            if let Some(w) = owner.get_webview_window(kind.label()) {
                lock(kind.slot()).page.ready();
                present(&w, kind);
            }
        });
    });
}

pub(crate) fn hide(w: &WebviewWindow) {
    let _ = w.hide();
    set_rendering(w, false);
    if let Some(kind) = Kind::of(w.label()) {
        let turn = lock(kind.slot()).page.hidden();
        unload_later(w.app_handle().clone(), kind, turn, UNLOAD_AFTER);
    }
}

fn unload_later(app: AppHandle, kind: Kind, turn: u64, after: Duration) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(after).await;
        let owner = app.clone();
        let _ = app.run_on_main_thread(move || unload(&owner, kind, turn));
    });
}

fn holding(kind: Kind) -> Holding {
    let wizard = lock(kind.slot()).wizard;
    Holding { busy: HOLDS.load(Ordering::SeqCst) > 0, wizard: wizard && !load().is_ok_and(|c| c.setup_done) }
}

/// Убрать из памяти окно, к которому не возвращались: вместе с последним окном уходят и процессы WebView2.
/// Только в главном потоке.
fn unload(app: &AppHandle, kind: Kind, turn: u64) {
    if !lock(kind.slot()).page.still_hidden(turn) {
        return;
    }
    let Some(w) = app.get_webview_window(kind.label()) else { return };
    if w.is_visible().unwrap_or(true) {
        return;
    }
    if holding(kind).keeps() {
        return unload_later(app.clone(), kind, turn, UNLOAD_RETRY);
    }
    {
        let mut slot = lock(kind.slot());
        // до первого показа окно стоит где попало: прежнее запомненное положение вернее
        if slot.restore.take().is_none() {
            slot.memory = place::remember(&w);
        }
        slot.page.gone();
    }
    match w.destroy() {
        Ok(()) => startup_log(&format!("окно {} убрано из памяти", kind.label())),
        Err(e) => startup_log(&format!("окно {} не убрано из памяти: {e}", kind.label())),
    }
}

/// Главное окно при запуске с окном. Создаётся сразу, чтобы о неудаче узнал тот, кто запускал.
pub(crate) fn open_main(app: &AppHandle) -> tauri::Result<()> {
    lock(Kind::Main.slot()).page.want_show();
    build(app, Kind::Main)
}

/// Только в главном потоке.
pub(crate) fn show_main_window(app: &AppHandle) {
    request_show(app, Kind::Main);
}

/// Показать или спрятать мини-окно в правом нижнем углу. Только в главном потоке.
pub(crate) fn toggle_mini_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(Kind::Mini.label()) {
        if w.is_visible().unwrap_or(false) {
            return hide(&w);
        }
    }
    // второй щелчок, пока окно ещё грузится: передумали
    let cancelled = {
        let mut slot = lock(Kind::Mini.slot());
        slot.page.show_pending().then(|| slot.page.hidden())
    };
    match cancelled {
        Some(turn) => unload_later(app.clone(), Kind::Mini, turn, UNLOAD_AFTER),
        None => request_show(app, Kind::Mini),
    }
}

/// Если интерфейс так и не загрузился — сказать об этом, а не показывать пустое окно.
fn watch_ui(app: AppHandle) {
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

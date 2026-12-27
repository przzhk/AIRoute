//! Окно AIRoute. Одна страница на два окна: главное и мини (index.html#mini).

mod components;
#[cfg(feature = "demo")]
mod demo;
mod ipc;
mod kit;
mod server;
mod setup;
mod store;
mod views;
mod windows;

use leptos::mount::mount_to;
use leptos::prelude::*;
use store::Store;
use wasm_bindgen::prelude::*;
use windows::{App, Mini};

#[wasm_bindgen]
extern "C" {
    /// Из index.html: журнал программы и текст на странице.
    #[wasm_bindgen(js_name = reportUiError)]
    fn report_ui_error(msg: &str);
}

fn main() {
    std::panic::set_hook(Box::new(|panic| {
        let text = panic.to_string();
        leptos::logging::error!("{text}");
        report_ui_error(&text);
    }));

    let mini = window().location().hash().is_ok_and(|hash| hash == "#mini");
    let label = if mini { "mini" } else { "main" };
    #[cfg(feature = "demo")]
    demo::install(label);
    kit::dom::mark_root("window", label);
    kit::dom::watch_visibility();
    let root = document().get_element_by_id("root").expect("в index.html есть #root").unchecked_into();
    mount_to(root, move || {
        provide_context(Store::new());
        if mini {
            view! { <Mini /> }.into_any()
        } else {
            view! { <App /> }.into_any()
        }
    })
    .forget();
    // заставка сделала своё: иначе экранный диктор так и читает «AIRoute загружается…»
    if let Some(boot) = document().get_element_by_id("boot") {
        boot.remove();
    }
    request_animation_frame(|| store::quietly(ipc::api::ui_ready(), |()| {}));
}

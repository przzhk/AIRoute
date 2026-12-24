//! Мастер первой настройки.

pub mod apps_step;
pub mod power_step;
pub mod proxy_step;
pub mod restart_list;
pub mod screen;
pub mod setup_checks;
pub mod tool_offers;

use leptos::prelude::*;

#[component]
pub fn Setup(on_close: Callback<()>) -> impl IntoView {}

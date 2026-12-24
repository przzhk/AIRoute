//! Главная: схема, связь и защита.

pub mod check_result;
pub mod conn_panel;
pub mod event_list;
pub mod guard_panel;
pub mod speed;

use crate::windows::Tab;
use leptos::prelude::*;

#[component]
pub fn Home(go: Callback<Tab>, open_setup: Callback<()>) -> impl IntoView {}

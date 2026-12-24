//! Два окна и рама главного: меню, полоса сверху, смена разделов.

mod app;
mod mini;
mod rail;
mod rail_state;
mod section;
mod sections;
mod setup_wizard;
mod titlebar;

pub use app::App;
pub use mini::Mini;
pub use sections::Tab;

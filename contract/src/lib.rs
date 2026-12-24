//! Договор окна с программой: что приходит в окно и что оно отправляет. Одни типы для обеих сторон,
//! поэтому здесь только данные, без Windows, сети и DOM: крейт собирается и под WASM.

mod events;
mod options;
mod replies;
mod state;

pub use events::{EventKind, InstallProgress, LinkEvent, Release, Stage, UpdateProgress};
pub use options::OptionName;
pub use replies::{Applied, CheckItem, ConnLog, Decision, HostStat, LatencyPoint, ParsedProxy, RouteOf, Stats, Status, UpdateInfo};
pub use state::{
    AppId, AppView, FrozenView, Group, GuardView, LinkPhase, LinkView, ProxyView, State, Theme, Tool, ToolView, ToolsView, MAX_CHECK_MIN,
};

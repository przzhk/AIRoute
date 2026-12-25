//! Договор окна с программой: что приходит в окно и что оно отправляет. Одни типы для обеих сторон,
//! поэтому здесь только данные, без Windows, сети и DOM: крейт собирается и под WASM.

mod events;
mod options;
mod replies;
mod reputation;
mod server;
mod state;

pub use events::{EventKind, InstallProgress, LinkEvent, Release, Stage, UpdateProgress};
pub use options::OptionName;
pub use replies::{Applied, CheckItem, ConnLog, Decision, HostStat, LatencyPoint, ParsedProxy, RouteOf, Stats, Status, UpdateInfo};
pub use reputation::{
    exit_address, refused, AiReport, Finding, Gap, NetKind, Network, RepPage, RepSource, Report, Reputation, SourceReport,
};
pub use server::{
    ServerAuth, ServerDone, ServerLogin, ServerPlan, ServerProgress, ServerReply, ServerStep, ServerView, SERVER_CANCELLED, SERVER_CLOSED,
};
pub use state::{
    AppId, AppOffer, AppView, FrozenView, Group, GuardView, Installable, LinkPhase, LinkView, ProxyView, State, Theme, Tool, ToolView, ToolsView, Way,
    MAX_CHECK_MIN,
};

/// Значение уходит ровно таким JSON и читается из него обратно без потерь.
#[cfg(test)]
fn roundtrip<T>(value: T, json: serde_json::Value)
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    assert_eq!(serde_json::to_value(&value).unwrap(), json);
    assert_eq!(serde_json::from_value::<T>(json).unwrap(), value);
}

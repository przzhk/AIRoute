//! `State` for the UI from the config and observed facts (copy of the pure half of src-tauri/src/view.rs).

use airoute_contract::{AppId, AppView, FrozenView, Group, GuardView, LinkView, ProxyView, ServerView, State, Theme, ToolsView};
use airoute_core::config::{Config, ProxyEntry, ServerRecord};
use airoute_core::hosts::{self, GROUPS, PRESETS};

pub struct Facts {
    /// The relay is up and listening on the configured port.
    pub relay_alive: bool,
    /// The system proxy points at AIRoute.
    pub pac: bool,
    pub relay_error: String,
    pub apply_errors: Vec<String>,
    pub apps: Vec<AppView>,
    pub antigravity_installed: bool,
    pub autostart: bool,
    pub revision: u64,
    pub country: String,
    pub ip: String,
    pub link: LinkView,
    pub frozen: Vec<FrozenView>,
    pub released: bool,
    pub tools: ToolsView,
    pub stale: Vec<AppId>,
}

pub fn routing_active(ready: bool, pac: bool, proxies: usize) -> bool {
    ready && pac && proxies > 0
}

pub fn build_state(c: &Config, f: Facts, on_since: impl FnOnce(bool) -> i64) -> State {
    let on = routing_active(f.relay_alive, f.pac, c.proxies.len());
    State {
        proxies: c.proxies.iter().map(|e| proxy_view(c, e)).collect(),
        active: c.active_proxy().map(|e| e.id.clone()),
        home: c.proxies.iter().map(|e| &e.id).find(|id| **id == c.home_proxy).cloned(),
        failover: c.failover,
        relay_port: c.relay_port,
        relay_error: f.relay_error,
        apply_errors: f.apply_errors,
        on,
        on_since: on_since(on),
        revision: f.revision,
        antigravity: c.antigravity,
        antigravity_installed: f.antigravity_installed,
        env_vars: c.env_vars,
        autostart: f.autostart,
        auto_check_min: c.auto_check_min,
        notify: c.notify,
        theme: theme_view(&c.theme),
        // the updater lives in the Mac app
        last_update_check: None,
        setup_done: c.setup_done,
        groups: group_views(GROUPS),
        groups_on: c.groups.clone(),
        presets: group_views(PRESETS),
        presets_on: c.presets.clone(),
        extra_domains: c.extra_domains.join("\n"),
        domains: c.domains(),
        apps: f.apps,
        stale: f.stale.into_iter().filter(|&id| id != AppId::Antigravity || c.groups.get("antigravity") == Some(&true)).collect(),
        country: f.country,
        ip: f.ip,
        version: crate::protocol::VERSION.into(),
        link: f.link,
        guard: GuardView { protect: c.protect, freeze: c.freeze, released: f.released, frozen: f.frozen },
        tools: f.tools,
        servers: c.servers.iter().map(|s| server_view(c, s)).collect(),
    }
}

fn server_view(c: &Config, s: &ServerRecord) -> ServerView {
    ServerView { id: s.id.clone(), host: s.host.clone(), port: s.port, user: s.user.clone(), proxies: c.server_proxies(s) }
}

fn theme_view(saved: &str) -> Theme {
    match saved {
        "light" => Theme::Light,
        "dark" => Theme::Dark,
        _ => Theme::System,
    }
}

fn group_views(sets: &[hosts::Group]) -> Vec<Group> {
    let view = |g: &hosts::Group| Group {
        id: g.id.into(),
        name: g.name.into(),
        hint: g.hint.into(),
        domains: g.domains.iter().map(|&d| d.into()).collect(),
    };
    sets.iter().map(view).collect()
}

pub fn proxy_label(e: &ProxyEntry) -> String {
    if e.name.is_empty() {
        e.proxy.display()
    } else {
        e.name.clone()
    }
}

fn proxy_view(c: &Config, e: &ProxyEntry) -> ProxyView {
    ProxyView {
        id: e.id.clone(),
        name: proxy_label(e),
        scheme: e.proxy.scheme.clone(),
        display: e.proxy.display(),
        active: c.active_proxy().is_some_and(|a| a.id == e.id),
        incomplete: e.proxy.incomplete(),
    }
}

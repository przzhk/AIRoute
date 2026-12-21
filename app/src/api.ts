import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type ProxyView = { id: string; name: string; scheme: string; display: string; active: boolean; incomplete?: boolean };
export type Group = { id: string; name: string; hint: string; domains: string[] };
export type AppView = { id: string; name: string; running: boolean; routed: boolean };
export type State = {
  revision: number;
  proxies: ProxyView[]; active: string | null; failover: boolean; relayPort: number; relayAlive: boolean; on: boolean;
  systemPAC: boolean; systemPACNow: boolean; claudeCode: boolean; codexCLI: boolean; antigravity: boolean; antigravityInstalled: boolean;
  envVars: boolean; autostart: boolean; autoCheckMin: number; notify: boolean; theme: string; updateUrl: string;
  groups: Group[]; groupsOn: Record<string, boolean>; presets: Group[]; presetsOn: Record<string, boolean>;
  extraDomains: string; domains: string[]; apps: AppView[]; country: string; ip: string; version: string; configDir: string; onSince: number; codexInstalled?: boolean; relayError?: string; setupDone?: boolean;
};
export type CheckItem = { id: string; name: string; status: "ok" | "warn" | "fail"; text: string; ms: number | null };
export type HostStat = { host: string; up: number; down: number; conns: number; errors: number };
export type ConnLog = { ts: number; host: string; via: string; up: number; down: number; ms: number; error: string | null };
export type Stats = { active: number; total_up: number; total_down: number; hosts: HostStat[]; log: ConnLog[] };
export type Result = { state: State; msgs: string[] };

export const api = {
  state: () => invoke<State>("get_state"),
  parse: (raw: string) => invoke<{ display: string; scheme: string }>("parse_proxy_cmd", { raw }),
  addProxy: (raw: string, name: string) => invoke<Result>("add_proxy", { raw, name }),
  updateProxy: (id: string, raw: string, name: string) => invoke<Result>("update_proxy", { id, raw, name }),
  removeProxy: (id: string) => invoke<Result>("remove_proxy", { id }),
  setActive: (id: string) => invoke<Result>("set_active", { id }),
  moveProxy: (id: string, up: boolean) => invoke<Result>("move_proxy", { id, up }),
  ping: (id: string) => invoke<number>("ping_proxy", { id }),
  set: (name: string, value: unknown) => invoke<Result>("set_option", { name, value }),
  setExtra: (text: string) => invoke<Result>("set_extra_domains", { text }),
  checks: () => invoke<CheckItem[]>("run_checks"),
  speed: () => invoke<number>("run_speed"),
  stats: () => invoke<Stats>("get_stats"),
  resetStats: () => invoke<void>("reset_stats"),
  latency: () => invoke<[number, number | null][]>("get_latency"),
  restartApp: (id: string) => invoke<string>("restart_app", { id }),
  turnOff: () => invoke<Result>("turn_off"),
  openLog: () => invoke<void>("open_log"),
  openDir: () => invoke<void>("open_dir"),
  exportSettings: (path: string, withPasswords: boolean) => invoke<string>("export_settings", { path, withPasswords }),
  importSettings: (path: string) => invoke<Result>("import_settings", { path }),
  checkUpdate: () => invoke<{ available: boolean; version?: string; notes?: string; fallback: boolean }>("check_update"),
  setUpdateUrl: (url: string) => invoke<Result>("set_update_url", { url }),
  installUpdate: () => invoke<void>("install_update"),
  launchApp: (id: string) => invoke<string>("launch_app", { id }),
  toggleMini: () => invoke<void>("toggle_mini"),
  showMain: () => invoke<void>("show_main"),
};

export function on<T>(event: string, cb: (p: T) => void) {
  const un = listen<T>(event, (e) => cb(e.payload));
  return () => { un.then((f) => f()); };
}

export const fmtBytes = (n: number) => {
  if (n < 1024) return `${n} Б`;
  const u = ["КБ", "МБ", "ГБ", "ТБ"];
  let i = -1;
  do { n /= 1024; i++; } while (n >= 1024 && i < u.length - 1);
  return `${n.toFixed(n < 10 ? 1 : 0)} ${u[i]}`;
};

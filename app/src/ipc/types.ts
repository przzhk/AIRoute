// Что приходит из программы (src-tauri) и что ей отправляется.

export type AppId = "claude" | "chatgpt" | "antigravity" | "cursor";
export type Theme = "system" | "light" | "dark";
/** Настройка, от которой зависит маршрут: группа адресов или набор. */
export type RouteOption = `group:${string}` | `preset:${string}`;

export type ProxyView = { id: string; name: string; scheme: string; display: string; active: boolean; incomplete?: boolean };
export type Group = { id: string; name: string; hint: string; domains: string[] };
export type AppView = { id: AppId; name: string; running: boolean; routed: boolean };
export type State = {
    revision: number;
    proxies: ProxyView[]; active: string | null; failover: boolean; relayPort: number; relayAlive: boolean; relayError: string;
    on: boolean; onSince: number; systemPAC: boolean; systemPACNow: boolean;
    claudeCode: boolean; codexCLI: boolean; codexInstalled: boolean; antigravity: boolean; antigravityInstalled: boolean; envVars: boolean;
    autostart: boolean; autoCheckMin: number; notify: boolean; theme: Theme; setupDone: boolean; updateUrl: string;
    groups: Group[]; groupsOn: Record<string, boolean>; presets: Group[]; presetsOn: Record<string, boolean>;
    extraDomains: string; domains: string[]; apps: AppView[]; country: string; ip: string; version: string; configDir: string;
};

/** Настройки, которые меняются через set_option, и значение каждой. */
export type Options = {
    togglePower: null;
    systemPAC: boolean; claudeCode: boolean; codexCLI: boolean; antigravity: boolean; envVars: boolean;
    failover: boolean; autostart: boolean; notify: boolean; setupDone: boolean; theme: Theme; autoCheckMin: number;
    [group: `group:${string}`]: boolean;
    [preset: `preset:${string}`]: boolean;
};

export type CheckItem = { id: string; name: string; status: "ok" | "warn" | "fail"; text: string; ms: number | null };
export type HostStat = { host: string; up: number; down: number; conns: number; errors: number };
export type ConnLog = { ts: number; host: string; via: string; up: number; down: number; ms: number; error: string | null };
export type Stats = { active: number; total_up: number; total_down: number; hosts: HostStat[]; log: ConnLog[] };
/** Время замера (мс) и задержка; null, если связи не было. */
export type LatencyPoint = [number, number | null];
/** Ответ команды, которая меняет настройки: новое состояние и что сказать человеку. */
export type Result = { state: State; msgs: string[] };
export type UpdateCheck = { available: boolean; version?: string; notes?: string; fallback: boolean };

/** События программы и то, что они несут. */
export type Events = {
    state: State;
    latency: LatencyPoint;
    stats: Stats;
    update: { version: string; notes: string | null };
};

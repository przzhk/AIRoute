// Что приходит из программы (src-tauri) и что ей отправляется. Договор: team/CONTRACT.md, core/src/link.rs.

export type AppId = "claude" | "chatgpt" | "antigravity" | "cursor";
export type Theme = "system" | "light" | "dark";
/** Настройка, от которой зависит маршрут: группа адресов или набор. */
export type RouteOption = `group:${string}` | `preset:${string}`;

export type ProxyView = { id: string; name: string; scheme: string; display: string; active: boolean; incomplete?: boolean };
export type Group = { id: string; name: string; hint: string; domains: string[] };
export type AppView = { id: AppId; name: string; running: boolean; routed: boolean };

/** Что сейчас со связью через прокси. */
export type LinkPhase = "off" | "starting" | "online" | "checking" | "reconnecting" | "offline" | "blocked";
export type Link = {
    phase: LinkPhase;
    /** С какого момента эта фаза, мс с 1970. */
    since: number;
    /** Обычными словами; пусто, когда всё хорошо. */
    reason: string;
    /** Номер текущей попытки переподключиться; 0, когда связь есть. */
    attempt: number;
    /** Когда следующая попытка, мс с 1970. */
    nextTryAt: number | null;
    /** Работает запасной прокси, программа вернётся к выбранному. */
    onBackup: boolean;
};

/** Замороженная программа. */
export type Frozen = { id: AppId; name: string; processes: number; since: number };
/** Защита от утечки: настройки и то, что она сейчас держит. */
export type Guard = { protect: boolean; freeze: boolean; released: boolean; frozen: Frozen[] };

/** Инструмент для терминала: идёт вместе с программой, отдельного переключателя нет. */
export type ToolId = "claudeCode" | "codexCli";
export type Tool = { installed: boolean; connected: boolean; running: boolean };

export type State = {
    revision: number;
    proxies: ProxyView[]; active: string | null; failover: boolean; relayPort: number; relayAlive: boolean; relayError: string;
    on: boolean; onSince: number; systemPAC: boolean; systemPACNow: boolean;
    antigravity: boolean; antigravityInstalled: boolean; envVars: boolean;
    autostart: boolean; autoCheckMin: number; notify: boolean; theme: Theme; setupDone: boolean;
    groups: Group[]; groupsOn: Record<string, boolean>; presets: Group[]; presetsOn: Record<string, boolean>;
    extraDomains: string; domains: string[]; apps: AppView[]; country: string; ip: string; version: string; configDir: string;
    link: Link; guard: Guard; tools: Record<ToolId, Tool>;
    /** Когда в последний раз искали обновления, мс с 1970. */
    lastUpdateCheck: number | null;
};

/** Настройки, которые меняются через set_option, и значение каждой. */
export type Options = {
    togglePower: null;
    systemPAC: boolean; antigravity: boolean; envVars: boolean; protect: boolean; freeze: boolean;
    failover: boolean; autostart: boolean; notify: boolean; setupDone: boolean; theme: Theme;
    /** 0 выключает проверку, иначе от 1 до 1440 минут. */
    autoCheckMin: number;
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
export type UpdateCheck = { available: boolean; version?: string; notes?: string };

export type LinkEventKind = "lost" | "back" | "blocked" | "frozen" | "thawed" | "switched" | "returned" | "network" | "wake";
/** Строка журнала защиты. */
export type LinkEvent = { ts: number; kind: LinkEventKind; text: string };

/** Куда пойдёт адрес, который набрал человек. */
export type Route = { host: string; route: "proxy" | "blocked" | "direct"; group: string | null };

/** Ход установки инструмента для терминала. */
export type InstallStage = "prepare" | "download" | "install" | "connect";
export type InstallProgress = { tool: ToolId; stage: InstallStage; percent: number | null };

/** События программы и то, что они несут. */
export type Events = {
    state: State;
    latency: LatencyPoint;
    stats: Stats;
    update: { version: string; notes: string | null };
    install: InstallProgress;
    update_progress: { percent: number | null };
    link_event: LinkEvent;
};

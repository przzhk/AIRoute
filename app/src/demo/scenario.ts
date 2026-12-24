// Состояние программы, собранное из адреса страницы. Без времени и без DOM: часы передаются снаружи.
import type { AppId, AppView, LinkPhase, State, ToolId } from "../ipc/types";
import { GROUPS, LONG_PROXIES, manyDomains, manyProxies, PRESETS, PROXIES } from "./data";

export const PHASES: LinkPhase[] = ["off", "starting", "online", "checking", "reconnecting", "offline", "blocked"];
export const APP_IDS: AppId[] = ["claude", "chatgpt", "antigravity", "cursor"];
const TOOLS: ToolId[] = ["claudeCode", "codexCli"];
const NAMES: Record<AppId, string> = { claude: "Claude", chatgpt: "ChatGPT", antigravity: "Antigravity", cursor: "Grok Build" };
const LONG_NAMES: Record<AppId, string> = { claude: "Claude для Windows и Claude Code", chatgpt: "ChatGPT вместе с Codex CLI", antigravity: "Antigravity IDE Preview", cursor: "Grok Build, бывший Cursor" };

const list = <T extends string>(value: string | null, all: readonly T[], otherwise: T[]): T[] =>
    value === null ? otherwise : all.filter((x) => value.split(",").includes(x));

export type Scenario = {
    state: State;
    /** Что установлено на «этом компьютере». */
    installed: Record<AppId, boolean>;
    running: AppId[];
};

/** Что меняется вместе с фазой связи: страна, причина, заморозка. */
export function withPhase(s: State, phase: LinkPhase, now: number): State {
    const on = phase !== "off";
    const bad = phase === "reconnecting" || phase === "offline" || phase === "blocked";
    const country = phase === "blocked" ? "RU" : phase === "starting" ? "" : "NL";
    const frozen = bad && s.guard.freeze && !s.guard.released
        ? s.apps.filter((a) => a.running && (s.groupsOn[a.id === "chatgpt" ? "openai" : a.id] || s.presetsOn[a.id]))
            .map((a, i) => ({ id: a.id, name: a.name, processes: 6 - i, since: now - 4000 }))
        : [];
    const reason = { off: "", starting: "", online: "", checking: "", reconnecting: "Прокси не отвечает.", offline: "Нет подключения к сети.", blocked: "Прокси вышел в России." }[phase];
    return {
        ...s, on, onSince: on ? now - 3_725_000 : 0, systemPAC: on, systemPACNow: on, country,
        ip: phase === "online" || phase === "checking" ? "203.0.113.24" : phase === "blocked" ? "198.51.100.7" : "",
        apps: s.apps.map((a) => ({ ...a, routed: on && !!(s.groupsOn[a.id === "chatgpt" ? "openai" : a.id] || s.presetsOn[a.id]) })),
        link: {
            phase, since: now - (phase === "online" ? 3_725_000 : phase === "off" ? 180_000 : 90_000), reason,
            attempt: phase === "reconnecting" ? 3 : 0, nextTryAt: phase === "reconnecting" ? now + 8000 : null, onBackup: s.link.onBackup,
        },
        guard: { ...s.guard, frozen },
    };
}

export function scenario(params: URLSearchParams, now: number): Scenario {
    const phase = PHASES.find((p) => p === params.get("demo")) ?? "online";
    const long = params.has("long");
    const installedIds = list(params.get("apps"), APP_IDS, APP_IDS);
    const running = list(params.get("running"), APP_IDS, ["claude", "chatgpt"]).filter((id) => installedIds.includes(id));
    const routed = list(params.get("routed"), APP_IDS, APP_IDS);
    const tools = list(params.get("tools"), TOOLS, ["claudeCode"]);
    const empty = params.has("noproxy");
    const theme = params.get("theme");
    const apps: AppView[] = APP_IDS.map((id) => ({ id, name: (long ? LONG_NAMES : NAMES)[id], running: running.includes(id), routed: false }));
    const count = Number(params.get("proxies"));
    const proxies = empty ? [] : count > 0 ? manyProxies(count) : long ? LONG_PROXIES : PROXIES;
    const tool = (id: ToolId) => ({ installed: tools.includes(id), connected: tools.includes(id) && phase !== "off", running: false });

    const base: State = {
        revision: 1, proxies, active: empty ? null : params.has("backup") ? "p3" : "p1", failover: true, relayPort: 17890, relayAlive: !params.has("relay"),
        relayError: params.has("relay") ? "Порт 17890 занят другой программой." : "",
        on: false, onSince: 0, systemPAC: false, systemPACNow: false,
        antigravity: false, antigravityInstalled: installedIds.includes("antigravity"), envVars: false,
        autostart: true, autoCheckMin: 10, notify: true, theme: theme === "dark" || theme === "light" ? theme : "system",
        setupDone: !params.has("setup"),
        groups: params.has("many") ? manyDomains(GROUPS) : GROUPS, groupsOn: { claude: routed.includes("claude"), openai: routed.includes("chatgpt"), antigravity: routed.includes("antigravity"), other: false },
        presets: PRESETS, presetsOn: { cursor: routed.includes("cursor"), perplexity: true },
        extraDomains: "", domains: ["claude.ai", "anthropic.com", "chatgpt.com", "openai.com", "antigravity.google"],
        apps, country: "", ip: "", version: "2.5.0", configDir: "C:\\Users\\demo\\AppData\\Roaming\\AIRoute",
        link: { phase: "off", since: now, reason: "", attempt: 0, nextTryAt: null, onBackup: params.has("backup") },
        guard: { protect: params.get("protect") !== "0", freeze: params.get("freeze") !== "0", released: params.has("released"), frozen: [] },
        tools: { claudeCode: tool("claudeCode"), codexCli: tool("codexCli") },
        lastUpdateCheck: now - 42 * 60_000,
    };
    return {
        state: withPhase(base, empty ? "off" : phase, now),
        installed: Object.fromEntries(APP_IDS.map((id) => [id, installedIds.includes(id)])) as Record<AppId, boolean>,
        running,
    };
}

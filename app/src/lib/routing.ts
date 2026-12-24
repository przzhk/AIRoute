// Какие программы и сервисы идут через прокси.
import type { AppId, AppView, RouteOption, State } from "../ipc/types";

/** Настройка, которая отвечает за маршрут программы. */
export const ROUTE: Record<AppId, RouteOption> = { claude: "group:claude", chatgpt: "group:openai", antigravity: "group:antigravity", cursor: "preset:cursor" };

export const isRouted = (st: State, option: RouteOption) =>
    option.startsWith("preset:") ? !!st.presetsOn[option.slice(7)] : !!st.groupsOn[option.slice(6)];

export const isInstalled = (a: AppView, installed: Record<string, boolean>) => a.running || installed[a.id] !== false;

/** «Ещё сервисы»: всё, что выбирается помимо программ. Cursor — программа и стоит в их списке. */
export const otherServices = (st: State) => [
    ...st.groups.filter((g) => g.id === "other").map((g) => ({ ...g, key: `group:${g.id}` as const })),
    ...st.presets.filter((p) => p.id !== "cursor").map((p) => ({ ...p, key: `preset:${p.id}` as const })),
];

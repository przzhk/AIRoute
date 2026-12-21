import type { AppView, Result, State } from "../api";
import { errText, toast } from "../ui";

export type ViewProps = { st: State; setSt: (s: State) => void };

/** Настройка, которая отвечает за маршрут программы. */
export const ROUTE: Record<string, string> = { claude: "group:claude", chatgpt: "group:openai", antigravity: "group:antigravity", cursor: "preset:cursor" };

export const isRouted = (st: State, option: string) =>
  option.startsWith("preset:") ? !!st.presetsOn[option.slice(7)] : !!st.groupsOn[option.slice(6)];

export const isInstalled = (a: AppView, installed: Record<string, boolean>) => a.running || installed[a.id] !== false;

export function appStatus(a: AppView, installed: Record<string, boolean>): [string, string] {
  if (!isInstalled(a, installed)) return ["st-idle", "не установлена"];
  if (!a.running) return ["st-idle", "не запущена"];
  return a.routed ? ["st-on", "через прокси"] : ["st-direct", "напрямую"];
}

export const listText = (items: string[]) => new Intl.ListFormat("ru", { type: "conjunction" }).format(items);

/** Выполнить действие, обновить состояние и показать сообщения. */
export async function act(p: Promise<Result>, setSt: (s: State) => void) {
  try {
    const r = await p;
    setSt(r.state);
    const msgs = (r.msgs ?? []).filter((m) => !/Codex CLI не найден/i.test(m));
    if (msgs.length) toast(msgs, msgs.some((m) => /не удалось|ошибк|не найден|сначала/i.test(m)) ? "err" : "ok");
    return r;
  } catch (e) {
    toast(errText(e), "err");
    throw e;
  }
}

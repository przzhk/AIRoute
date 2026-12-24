// Какие станции стоят на схеме и что под каждой написано. Без DOM.
import type { AppId, LinkPhase, State } from "../../ipc/types.ts";
import { isInstalled, isRouted, ROUTE } from "../../lib/routing.ts";

export type StationId = AppId | "rest";
export type Station = {
    id: StationId;
    name: string;
    /** Идёт через прокси по выбору человека. Выключенная станция висит отдельно от линии. */
    on: boolean;
    frozen: boolean;
    status: string;
    /** Адреса, по трафику которых на ветке бегут капсулы. */
    domains: string[];
    /** Значок последней станции, когда за ней один сервис. */
    logo?: string;
};

const groupDomains = (st: State, id: string) => st.groups.find((g) => g.id === id)?.domains ?? [];

function status(st: State, phase: LinkPhase, s: { on: boolean; frozen: boolean; running: boolean; installed: boolean }) {
    if (s.frozen) return "Заморожен";
    if (phase === "off" || !s.on) return "Напрямую";
    if (!s.installed) return "Сайт в браузере";
    if (!s.running) return "Не запущен";
    if (phase === "online") return "Работает";
    return phase === "starting" || phase === "checking" ? "Ждёт проверки" : "Нет связи";
}

/** Всё, что идёт через прокси помимо программ: наборы, «другие» и свои адреса. */
function rest(st: State, phase: LinkPhase): Station | null {
    const presets = st.presets.filter((p) => p.id !== "cursor" && st.presetsOn[p.id]);
    const other = !!st.groupsOn.other;
    const extra = st.extraDomains.split("\n").map((d) => d.trim()).filter(Boolean);
    const count = presets.length + (other ? 1 : 0) + extra.length;
    if (!count) return null;
    // один сервис называется по имени и со своим значком, несколько — общей станцией
    const single = count === 1 && presets.length === 1 ? presets[0] : null;
    const closed = count === 1 ? "Закрыт" : "Закрыты";
    return {
        id: "rest", name: single?.name ?? "Другие адреса", logo: single?.id, on: true, frozen: false,
        status: phase === "off" ? "Напрямую" : phase === "online" ? "Через прокси" : phase === "starting" || phase === "checking" ? "Ждёт проверки" : closed,
        domains: [...presets.flatMap((p) => p.domains), ...(other ? groupDomains(st, "other") : []), ...extra],
    };
}

export function stations(st: State, installed: Record<string, boolean>): Station[] {
    const phase = st.link.phase;
    const frozen = new Set(st.guard.frozen.map((f) => f.id));
    const list = st.apps
        .map((a) => ({ a, on: isRouted(st, ROUTE[a.id]), here: isInstalled(a, installed) }))
        .filter(({ on, here }) => on || here)
        .map(({ a, on, here }): Station => ({
            id: a.id, name: a.name, on, frozen: frozen.has(a.id),
            status: status(st, phase, { on, frozen: frozen.has(a.id), running: a.running, installed: here }),
            domains: a.id === "cursor" ? st.presets.find((p) => p.id === "cursor")?.domains ?? [] : groupDomains(st, ROUTE[a.id].slice(6)),
        }));
    const other = rest(st, phase);
    return other ? [...list, other] : list;
}

/** Открытые программы, которые после выключения выйдут в сеть обычным адресом. */
export const exposed = (st: State) => (st.on ? st.apps.filter((a) => a.running && isRouted(st, ROUTE[a.id])).map((a) => a.name) : []);

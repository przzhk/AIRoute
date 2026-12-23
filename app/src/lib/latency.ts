// Какие замеры задержки показывать. Без работающей связи нет ни свежего числа, ни живого конца графика.
import type { LatencyPoint, LinkPhase } from "../ipc/types.ts";

const STEP = 5000;

/**
 * shown — замеры, которым можно верить сейчас; after — сколько пустых пятисекундных мест оставить справа.
 * Пока связь не работает, успешные замеры после начала этой фазы не показываются: пользоваться прокси нельзя.
 * Неудачные остаются промежутком «без связи», но не в выключенном состоянии.
 */
export function visibleLatency(points: LatencyPoint[], phase: LinkPhase, since: number, now: number) {
    if (phase === "online") return { shown: points, after: 0 };
    const shown = points.filter(([ts, ms]) => ts < since || (ms === null && phase !== "off"));
    const last = shown[shown.length - 1];
    return { shown, after: last ? Math.max(0, Math.floor((now - last[0]) / STEP)) : 0 };
}

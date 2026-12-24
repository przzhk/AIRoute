// Какие замеры задержки показывать. Без работающей связи нет ни свежего числа, ни живого конца графика.
import type { LatencyPoint, LinkPhase } from "../ipc/types.ts";

/**
 * Замеры, которым можно верить сейчас. Пока связь не работает, успешные замеры после начала этой фазы не показываются:
 * пользоваться прокси нельзя. Неудачные остаются промежутком «без связи», но не в выключенном состоянии.
 */
export const visibleLatency = (points: LatencyPoint[], phase: LinkPhase, since: number) =>
    phase === "online" ? points : points.filter(([ts, ms]) => ts < since || (ms === null && phase !== "off"));

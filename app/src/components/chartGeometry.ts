import type { LatencyPoint } from "../ipc/types";

/** На графике 10 минут. */
const SPAN = 600_000;
/** Прокси спрашивают раз в 3–30 секунд. Перерыв длиннее — замеров не было, линия через него не идёт. */
const BREAK = 75_000;
/** Поля графика, px: слева подписи шкалы, снизу подписи времени. */
export const PAD = { left: 32, bottom: 20, top: 6 };

/** Где на графике размером width × height лежат линия, промежутки без связи и подписи шкалы. Место точки — её время. */
export function chartGeometry(points: LatencyPoint[], width: number, height: number, now: number) {
    const data = points.filter(([ts]) => ts > now - SPAN);
    const values = data.map((p) => p[1]).filter((v): v is number => v != null);
    const max = Math.max(300, Math.ceil((Math.max(0, ...values) * 1.15) / 100) * 100);
    const cw = Math.max(1, width - PAD.left - 4), ch = Math.max(1, height - PAD.bottom - PAD.top);
    const x = (ts: number) => PAD.left + cw * (1 - Math.max(0, now - ts) / SPAN);
    const y = (v: number) => PAD.top + ch - (v / max) * ch;

    const lines: [number, number][][] = [];
    const gaps: { key: number; x: number; width: number }[] = [];
    let line: [number, number][] = [];
    /** Последний ответ и начало промежутка без связи. */
    let answered: number | null = null, lost: number | null = null;
    const endLine = () => { if (line.length) lines.push(line); line = []; };
    const endGap = (at: number) => {
        if (lost !== null) gaps.push({ key: lost, x: x(lost), width: Math.max(2, x(at) - x(lost)) });
        lost = null;
    };
    data.forEach(([ts, ms], i) => {
        const before = i ? data[i - 1][0] : ts;
        const silent = ts - before > BREAK;
        if (silent) { endLine(); endGap(before); answered = null; }
        if (ms === null) {
            endLine();
            lost ??= answered ?? ts;
            return;
        }
        endGap(ts);
        line.push([x(ts), y(ms)]);
        answered = ts;
    });
    endLine();
    const last = data[data.length - 1];
    if (last) endGap(now - last[0] > BREAK ? last[0] : now);

    return {
        values, cw, ch, y, lines, gaps,
        head: last && last[1] !== null && now - last[0] <= BREAK ? lines[lines.length - 1].slice(-1)[0] : null,
        ticks: [0, Math.round(max / 200) * 100],
    };
}

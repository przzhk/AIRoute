import type { LatencyPoint } from "../ipc/types";

/** Замер раз в 5 секунд, на графике 10 минут. */
const SLOTS = 120;
/** Поля графика, px: слева подписи шкалы, снизу подписи времени. */
export const PAD = { left: 32, bottom: 20, top: 6 };

/** Где на графике размером width × height лежат линия, разрывы и подписи шкалы. */
/** after — пустые места справа: замеры кончились раньше, чем «сейчас». */
export function chartGeometry(points: LatencyPoint[], width: number, height: number, after = 0) {
    // пустые места слева, пока истории меньше 10 минут (undefined), и замеры без связи (null)
    const data: (number | null | undefined)[] = [
        ...Array(Math.max(0, SLOTS - points.length - after)).fill(undefined),
        ...points.map((p) => p[1]),
        ...Array(Math.min(SLOTS, after)).fill(undefined),
    ].slice(-SLOTS);
    const values = data.filter((v): v is number => v != null);
    const max = Math.max(300, Math.ceil((Math.max(0, ...values) * 1.15) / 100) * 100);
    const cw = Math.max(1, width - PAD.left - 4), ch = Math.max(1, height - PAD.bottom - PAD.top), dx = cw / (SLOTS - 1);
    const y = (v: number) => PAD.top + ch - (v / max) * ch;

    const lines: [number, number][][] = [];
    const gaps: [number, number][] = [];
    let line: [number, number][] = [];
    data.forEach((v, i) => {
        if (v != null) { line.push([PAD.left + i * dx, y(v)]); return; }
        if (line.length) lines.push(line);
        line = [];
        if (v === null) {
            const gap = gaps[gaps.length - 1];
            if (gap && gap[1] === i) gap[1] = i + 1;
            else gaps.push([Math.max(0, i - 1), i + 1]);
        }
    });
    if (line.length) lines.push(line);

    return {
        values, cw, ch, y, lines,
        gaps: gaps.map(([a, b]) => ({ key: a, x: PAD.left + a * dx, width: (Math.min(b, SLOTS - 1) - a) * dx })),
        head: data[SLOTS - 1] != null ? lines[lines.length - 1]?.slice(-1)[0] : null,
        ticks: [0, Math.round(max / 200) * 100],
    };
}

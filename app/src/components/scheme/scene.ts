// Одно время на всё поле: заливка, линия, посадка станций и иней считаются из одной пары чисел.
// Поэтому движение можно развернуть в любой момент с того места, где его застали. Без DOM.

export type Scene = {
    /** Насколько разлился цвет состояния из выключателя, 0…1. */
    flood: number;
    /** До какого расстояния от компьютера по линии дошли чернила, в пикселях. */
    reach: number;
};

export type Kind = "flood" | "drain" | "snap" | "recover" | "none";
export type Move = { kind: Kind; from: Scene; to: Scene; duration: number };

type Ease = (x: number) => number;

/** Кривая cubic-bezier как в CSS. */
export function bezier(x1: number, y1: number, x2: number, y2: number): Ease {
    const at = (a: number, b: number, t: number) => ((1 - 3 * b + 3 * a) * t + (3 * b - 6 * a)) * t * t + 3 * a * t;
    return (x) => {
        if (x <= 0) return 0;
        if (x >= 1) return 1;
        let lo = 0, hi = 1;
        for (let i = 0; i < 24; i++) {
            const mid = (lo + hi) / 2;
            if (at(x1, x2, mid) < x) lo = mid; else hi = mid;
        }
        return at(y1, y2, (lo + hi) / 2);
    };
}

const out = bezier(0.23, 1, 0.32, 1);
const flow = bezier(0.4, 0, 0.2, 1);

/** Сроки каждого движения: всего, потом начало и длина заливки и линии. */
const SPEC: Record<Exclude<Kind, "none">, { duration: number; flood: [number, number]; reach: [number, number]; ease: Ease }> = {
    // включение: цвет от бегунка, следом линия через выключатель к прокси и веткам
    flood: { duration: 880, flood: [0, 600], reach: [90, 790], ease: flow },
    // выключение быстрее: линия убирается к компьютеру, цвет стекает в бегунок
    drain: { duration: 350, flood: [40, 310], reach: [0, 300], ease: out },
    // опасность: быстро и жёстко
    snap: { duration: 200, flood: [0, 200], reach: [0, 200], ease: out },
    // восстановление мягче
    recover: { duration: 700, flood: [0, 300], reach: [0, 700], ease: flow },
};

export function plan(from: Scene, to: Scene): Move {
    const kind: Kind = to.flood < from.flood ? "drain" : to.flood > from.flood ? "flood"
        : to.reach < from.reach - 0.5 ? "snap" : to.reach > from.reach + 0.5 ? "recover" : "none";
    return { kind, from, to, duration: kind === "none" ? 0 : SPEC[kind].duration };
}

const clamp01 = (v: number) => Math.max(0, Math.min(1, v));

/** Что на поле через ms миллисекунд после начала движения. */
export function at(move: Move, ms: number): Scene {
    if (move.kind === "none" || ms >= move.duration) return move.to;
    const s = SPEC[move.kind];
    const part = (from: number, to: number, [delay, len]: [number, number], ease: Ease) => from + (to - from) * ease(clamp01((ms - delay) / len));
    return {
        flood: part(move.from.flood, move.to.flood, s.flood, out),
        reach: part(move.from.reach, move.to.reach, s.reach, s.ease),
    };
}

/** Моменты, по которым строятся кадры для WAAPI: примерно 30 в секунду, между ними ровный ход. */
export function samples(move: Move) {
    const n = Math.max(2, Math.ceil(move.duration / 32));
    return Array.from({ length: n + 1 }, (_, i) => (move.duration * i) / n);
}

/** Доля пройденного отрезка, начинающегося на расстоянии from и длиной len. */
export const fraction = (reach: number, from: number, len: number) => clamp01((reach - from) / (len || 1));

/** «Посадка» станции: от 0 до 1, пока чернила проходят последние пиксели перед ней. */
export const arrived = (reach: number, distance: number) => clamp01((reach - (distance - 36)) / 36);

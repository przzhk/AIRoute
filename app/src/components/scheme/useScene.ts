// Ведёт поле от фазы к фазе. Заливка, линия, посадка станций запускаются вместе из одной пары чисел (scene.ts),
// поэтому всё разворачивается с того места, где его застали. В покое анимаций не остаётся.
import { type RefObject, useLayoutEffect, useRef } from "react";
import { reducedMotion } from "../../lib/motion";
import type { Layout } from "./geometry";
import { arrived, at, type Move, plan, samples, type Scene } from "./scene";

export type Bucket = "off" | "wait" | "open" | "cut";

/** Докуда по линии доходят чернила: до преграды перед прокси или до самой дальней станции. */
const reachOf = (bucket: Bucket, l: Layout) => {
    if (bucket === "off") return 0;
    // пока проверяем, край доходит до самого прокси; обрыв останавливается перед ним, у преграды
    if (bucket === "wait") return l.proxyX - l.pcX;
    if (bucket === "cut") return l.stopX - l.pcX;
    return Math.ceil(Math.max(l.forkX - l.pcX, ...l.branches.map((b) => Math.hypot(l.tileX + l.tile - l.pcX, b.y - l.base)))) + 24;
};
export const sceneOf = (bucket: Bucket, l: Layout): Scene => ({ flood: bucket === "open" || bucket === "cut" ? 1 : 0, reach: reachOf(bucket, l) });

/** Круг заливки, который из выключателя накрывает всё поле. */
const radius = (l: Layout) => Math.ceil(Math.hypot(Math.max(l.swX, l.w - l.swX), Math.max(l.base, l.h - l.base))) + 2;

type Styles = { el: HTMLElement | SVGElement; style: (s: Scene) => Keyframe };

function parts(root: HTMLElement, l: Layout): Styles[] {
    const R = radius(l);
    const px = (v: number) => Math.round(v * 10) / 10;
    const all = (selector: string) => Array.from(root.querySelectorAll<HTMLElement | SVGElement>(selector));
    return [
        ...all("[data-flood]").map((el) => ({ el, style: (s: Scene) => ({ clipPath: `circle(${px(s.flood * R)}px at ${l.swX}px ${l.base}px)` }) })),
        ...all("[data-reach]").map((el) => ({ el, style: (s: Scene) => ({ clipPath: `circle(${px(s.reach)}px at ${l.pcX}px ${l.base}px)` }) })),
        ...all("[data-at]").map((el) => ({ el, style: (s: Scene) => ({ opacity: arrived(s.reach, Number(el.dataset.at)) }) })),
    ];
}

/** Станция чуть подаётся вперёд, когда до неё доходит линия. Только на ходу: в покое свой стиль не нужен. */
const settling = (root: HTMLElement): Styles[] => Array.from(root.querySelectorAll<HTMLElement>("[data-settle]"), (el) => ({
    el, style: (s: Scene) => ({ transform: `scale(${1 + 0.06 * Math.sin(Math.PI * arrived(s.reach, Number(el.dataset.settle)))})` }),
}));

const set = (list: Styles[], scene: Scene) => list.forEach(({ el, style }) => Object.assign(el.style, style(scene)));

export function useScene(root: RefObject<HTMLElement | null>, l: Layout | null, bucket: Bucket, key: string) {
    const run = useRef<{ move: Move; start: number; anims: Animation[] } | null>(null);
    const last = useRef<{ bucket: Bucket; scene: Scene } | null>(null);

    useLayoutEffect(() => {
        const el = root.current;
        if (!el || !l) return;
        const to = sceneOf(bucket, l);
        const list = parts(el, l);
        const prev = last.current;
        // что на экране прямо сейчас: середина прошлого движения или то, чем оно кончилось
        const running = run.current;
        const elapsed = running ? performance.now() - running.start : 0;
        const from = running && elapsed < running.move.duration ? at(running.move, elapsed) : prev?.scene;
        running?.anims.forEach((a) => a.cancel());
        run.current = null;
        set(list, to);
        last.current = { bucket, scene: to };

        // первое появление, новые размеры или скрытое окно: сразу конечный вид
        const changed = prev && (prev.bucket !== bucket || (running && elapsed < running.move.duration));
        if (!from || !changed || document.hidden) return;

        if (reducedMotion()) {
            const field = el.querySelector<HTMLElement>("[data-flood]");
            if (field && from.flood !== to.flood) {
                const full = `circle(${radius(l)}px at ${l.swX}px ${l.base}px)`;
                field.animate([{ clipPath: full, opacity: from.flood }, { clipPath: full, opacity: to.flood }], { duration: 200 });
            }
            return;
        }
        const move = plan(from, to);
        if (!move.duration) return;
        const times = samples(move);
        const scenes = times.map((t) => at(move, t));
        const forward = move.kind === "flood" || move.kind === "recover";
        const anims = [...list, ...(forward ? settling(el) : [])].map(({ el, style }) => el.animate(
            scenes.map((s, i) => ({ ...style(s), offset: times[i] / move.duration })),
            { duration: move.duration, easing: "linear", fill: "backwards" },
        ));
        run.current = { move, start: performance.now(), anims };
    }, [l, bucket, key]);
}

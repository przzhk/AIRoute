// Капсулы трафика: по одной на ветку, только когда её счётчики действительно выросли. Без трафика не движется ничего.
import { type RefObject, useEffect, useRef } from "react";
import { on } from "../../ipc/events";
import type { HostStat } from "../../ipc/types";
import { reducedMotion } from "../../lib/motion";
import { active } from "../../lib/activity";
import { length, type Layout, type Pt } from "./geometry";
import type { Station } from "./stations";

function launch(layer: HTMLElement, points: Pt[]) {
    const total = length(points);
    const frames: Keyframe[] = [];
    let done = 0;
    points.slice(1).forEach(([x, y], i) => {
        const [px, py] = points[i];
        const angle = Math.atan2(y - py, x - px) * (180 / Math.PI);
        const pose = (cx: number, cy: number) => `translate(${cx}px,${cy}px) rotate(${angle}deg)`;
        frames.push({ transform: pose(px, py), offset: done / total });
        done += Math.hypot(x - px, y - py);
        frames.push({ transform: pose(x, y), offset: Math.min(1, done / total) });
    });
    const el = document.createElement("i");
    el.className = "cap";
    layer.append(el);
    el.animate(frames, { duration: Math.min(1500, Math.max(800, total * 1.7)), easing: "linear" }).finished.then(() => el.remove(), () => el.remove());
}

export function useCapsules(layer: RefObject<HTMLElement | null>, l: Layout | null, stations: Station[], flowing: boolean) {
    const latest = useRef({ l, stations, flowing });
    latest.current = { l, stations, flowing };
    useEffect(() => {
        let prev: HostStat[] | null = null;
        return on("stats", ({ hosts }) => {
            const { l, stations, flowing } = latest.current;
            const moved = active(prev, hosts, stations);
            prev = hosts;
            const el = layer.current;
            if (!el || !l || !flowing || document.hidden || reducedMotion()) return;
            moved.forEach((i) => {
                if (stations[i].on && !stations[i].frozen && l.branches[i]) launch(el, [[l.pcX, l.base], ...l.branches[i].points]);
            });
        });
    }, []);
    // линия оборвалась или раскладка сменилась: то, что ещё в пути, убирается
    useEffect(() => { layer.current?.replaceChildren(); }, [l, flowing]);
}

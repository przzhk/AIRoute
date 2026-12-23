import { useLayoutEffect, useRef, useState } from "react";
import type { LatencyPoint } from "../ipc/types";
import { chartGeometry, PAD } from "./chartGeometry";

function useSize() {
    const ref = useRef<SVGSVGElement>(null);
    const [size, setSize] = useState({ w: 0, h: 0 });
    useLayoutEffect(() => {
        const el = ref.current;
        if (!el) return;
        const ro = new ResizeObserver(() => {
            const r = el.getBoundingClientRect();
            setSize({ w: r.width, h: r.height });
        });
        ro.observe(el);
        return () => ro.disconnect();
    }, []);
    return [ref, size] as const;
}

type Props = {
    points: LatencyPoint[];
    /** Пустые места справа, когда замеры кончились раньше «сейчас». */
    after?: number;
    /** Связь работает: у линии есть живой конец. */
    live?: boolean;
    /** Что написать, когда показывать нечего. */
    empty?: string;
};

/** График задержки за 10 минут: линия и отмеченные промежутки без связи. */
export function LatencyChart({ points, after = 0, live = true, empty = "Первые замеры появятся через несколько секунд" }: Props) {
    const [ref, { w: W, h: H }] = useSize();
    const { values, cw, ch, y, lines, gaps, head, ticks } = chartGeometry(points, W, H, after);
    const L = PAD.left;
    const times = [
        { text: "10 мин назад", x: L, anchor: "start" },
        { text: "5 мин", x: L + cw / 2, anchor: "middle" },
        { text: "сейчас", x: W - 2, anchor: "end" },
    ] as const;
    const label = values.length ? `Задержка за 10 минут, от ${Math.min(...values)} до ${Math.max(...values)} мс` : "Данных о задержке пока нет";
    return (
        <svg className="plot" ref={ref} role="img" aria-label={label}>
            {W > 0 && <>
                {ticks.map((v) => <g key={v}><line className="grid" x1={L} x2={W} y1={y(v)} y2={y(v)} /><text className="axis" x={L - 8} y={y(v) + 4} textAnchor="end">{v}</text></g>)}
                {times.map((t) => <text key={t.text} className="axis" x={t.x} y={H - 4} textAnchor={t.anchor}>{t.text}</text>)}
                {gaps.map((g) => <rect className="gap" key={g.key} x={g.x} y={PAD.top} width={g.width} height={ch} />)}
                {lines.map((s, i) => <polyline key={i} className="line" points={s.map((p) => p.join(",")).join(" ")} />)}
                {live && head && <circle className="head" cx={head[0]} cy={head[1]} r="3.5" />}
                {!lines.length && <text className="axis" x={L + cw / 2} y={PAD.top + ch / 2} textAnchor="middle">{empty}</text>}
            </>}
        </svg>
    );
}

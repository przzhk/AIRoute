// Линии схемы. Три слоя лежат друг на друге: серые пути, лаймовый передний край на нейтральном поле
// и чернила поверх залитого цвета (внутри заливки).
import { length, type Layout, rounded, trim } from "./geometry";
import type { Station } from "./stations";

const trunk = (l: Layout) => `M${l.pcX} ${l.base}H${l.forkX}`;
const joined = (l: Layout, stations: Station[]) => l.branches.flatMap((b, i) => (stations[i]?.on ? [b.d] : [])).join("");

function Svg({ l, className, reach, children }: { l: Layout; className: string; reach?: boolean; children: React.ReactNode }) {
    return (
        <svg className={`net ${className}`} width={l.w} height={l.h} viewBox={`0 0 ${l.w} ${l.h}`} aria-hidden data-reach={reach || undefined}>{children}</svg>
    );
}

export function RestLines({ l, stations, off }: { l: Layout; stations: Station[]; off: boolean }) {
    const main = off ? `M${l.pcX} ${l.base}H${l.gap[0]}M${l.gap[1]} ${l.base}H${l.proxyX}` : trunk(l);
    return (
        <Svg l={l} className="rest">
            <path d={main} />
            {!off && <path d={joined(l, stations)} />}
        </Svg>
    );
}

/** Выключенная программа висит на сером отрезке, не доставая до развилки. Рисуется поверх заливки. */
export const LooseLines = ({ l, stations }: { l: Layout; stations: Station[] }) => (
    <Svg l={l} className="loose">
        <path d={l.branches.flatMap((b, i) => (stations[i]?.on ? [] : [rounded(trim(b.points, Math.max(26, length(b.points) * 0.4)))])).join("")} />
    </Svg>
);

export const LiveEdge = ({ l, stations }: { l: Layout; stations: Station[] }) => (
    <Svg l={l} className="edge" reach><path d={trunk(l) + joined(l, stations)} /></Svg>
);

export function InkLines({ l, stations, broken }: { l: Layout; stations: Station[]; broken: boolean }) {
    const d = trunk(l) + joined(l, stations);
    return (
        <>
            <Svg l={l} className={`ghost${broken ? " on" : ""}`}><path d={d} /></Svg>
            <Svg l={l} className="ink" reach><path d={d} /></Svg>
        </>
    );
}

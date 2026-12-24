// Общее полотно большой схемы и мини-окна: фон, заливка состояния, линии, компьютер, выключатель и прокси.
import { type ReactNode, type RefObject, useRef } from "react";
import type { State } from "../../ipc/types";
import { countryName } from "../../lib/format";
import { Flag } from "../Flag";
import { I, Ico } from "../Ico";
import { PowerPill } from "../PowerPill";
import type { Layout } from "./geometry";
import { InkLines, LiveEdge, LooseLines, RestLines } from "./Lines";
import type { Station } from "./stations";
import { type Bucket, useScene } from "./useScene";
import { proxyLabel } from "./words";

const BUCKET: Record<State["link"]["phase"], Bucket> = {
    off: "off", starting: "wait", checking: "wait", online: "open", reconnecting: "cut", offline: "cut", blocked: "cut",
};
const TONE = { reconnecting: "amber", offline: "amber", blocked: "coral" } as Record<State["link"]["phase"], string | undefined>;

type Props = {
    st: State;
    box: RefObject<HTMLDivElement | null>;
    l: Layout | null;
    stations: Station[];
    onToggle: () => void;
    /** Без него прокси на линии не нажимается. */
    onProxy?: () => void;
    /** Текст поля; второй раз рисуется внутри заливки. */
    labels: (l: Layout, copy: boolean) => ReactNode;
    className?: string;
    children?: ReactNode;
};

export function Canvas({ st, box, l, stations, onToggle, onProxy, labels, className, children }: Props) {
    const phase = st.link.phase;
    const bucket = BUCKET[phase];
    useScene(box, l, bucket, stations.map((s) => `${s.id}${s.on ? 1 : 0}`).join());

    // цвет стекающей заливки остаётся тем, каким был
    const coloured = bucket === "open" || bucket === "cut";
    const tone = useRef("lime");
    const was = useRef(coloured);
    if (coloured) tone.current = TONE[phase] ?? "lime";
    const mix = was.current && coloured;
    was.current = coloured;
    // после обрыва ободы не бледнеют на тот миг, пока линия снова идёт к станциям
    const recovered = useRef(false);
    if (bucket === "cut") recovered.current = true;
    else if (bucket !== "open") recovered.current = false;

    const under = proxyLabel(phase, countryName(st.country));
    const hop = under === "Прокси" ? under : `Прокси: ${under}`;

    return (
        <div ref={box} className={className ? `scheme ${className}` : "scheme"} data-phase={phase} data-lit={coloured || undefined}
            data-tone={tone.current} data-inked={recovered.current || undefined} data-tauri-drag-region={className === "small" || undefined}>
            {l && (
                <>
                    <RestLines l={l} stations={stations} off={phase === "off"} />
                    <LiveEdge l={l} stations={stations} />
                    {labels(l, false)}

                    <div className="flood" data-flood data-mix={mix || undefined}>
                        <i className="tone lime" /><i className="tone amber" /><i className="tone coral" />
                        <InkLines l={l} stations={stations} broken={bucket === "cut"} />
                        {labels(l, true)}
                    </div>
                    {phase !== "off" && <LooseLines l={l} stations={stations} />}
                    {children}

                    <span className="spot pc" style={{ left: l.pcX, top: l.base, width: l.pcSize, height: l.pcSize }} title="Этот компьютер">
                        <Ico d={I.computer} />
                    </span>
                    <span className="spot sw-at" style={{ left: l.swX, top: l.base }}>
                        <PowerPill on={st.on} onToggle={onToggle} label="AIRoute: вести программы ИИ через прокси" />
                    </span>
                    <span className="barrier" style={{ left: l.barX, top: l.base }} data-on={phase === "blocked" || undefined} aria-hidden />
                    {onProxy ? (
                        <button type="button" className="spot hop" onClick={onProxy} aria-label={`${hop}. Открыть список`} title={hop}
                            style={{ left: l.proxyX, top: l.base, width: l.proxyR * 2, height: l.proxyR * 2 }}>
                            <i className="ring" data-at={l.proxyX - l.proxyR - l.pcX} />
                            <Flag code={st.country} size={l.proxyR} />
                        </button>
                    ) : (
                        <span className="spot hop" title={hop} style={{ left: l.proxyX, top: l.base, width: l.proxyR * 2, height: l.proxyR * 2 }}>
                            <i className="ring" data-at={l.proxyX - l.proxyR - l.pcX} />
                            <Flag code={st.country} size={l.proxyR} />
                        </span>
                    )}
                </>
            )}
        </div>
    );
}

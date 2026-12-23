// Поле со схемой линий на главной: компьютер, выключатель, прокси и станции программ. Цвет поля и есть состояние.
import { useMemo, useRef } from "react";
import type { State } from "../../ipc/types";
import { useAppIcons, useInstalled } from "../../store/native";
import { AppIcon } from "../AppIcon";
import { I, Ico } from "../Ico";
import { Canvas } from "./Canvas";
import { layout } from "./geometry";
import { Labels } from "./Labels";
import { type Station, stations as stationsOf } from "./stations";
import { useCapsules } from "./useCapsules";
import { useSize } from "./useSize";

// значки, которые сами уже плитки: занимают станцию целиком, под ними их же цвет, иначе по скруглениям сквозит белое.
// Остальные знаки лежат прямо на белой плитке станции
const FULL: Record<string, string> = { chatgpt: "#fff", cursor: "#000" };

type Props = {
    st: State;
    onToggle: () => void;
    onStation: (id: Station["id"]) => void;
    onProxy: () => void;
};

export function Field({ st, onToggle, onStation, onProxy }: Props) {
    const box = useRef<HTMLDivElement>(null);
    const capsules = useRef<HTMLDivElement>(null);
    const size = useSize(box);
    const icons = useAppIcons();
    const installed = useInstalled();
    const list = stationsOf(st, installed);
    const l = useMemo(() => (size ? layout(size.w, size.h, list.length) : null), [size, list.length]);
    useCapsules(capsules, l, list, st.link.phase === "online");

    return (
        <Canvas st={st} box={box} l={l} stations={list} onToggle={onToggle} onProxy={onProxy}
            labels={(l, copy) => <Labels st={st} l={l} stations={list} copy={copy} />}>
            <div className="caps" ref={capsules} aria-hidden />
            {l && list.map((s, i) => {
                const b = l.branches[i];
                const distance = Math.hypot(l.tileX - l.pcX, b.y - l.base);
                const delay = s.frozen ? undefined : `${i * 70}ms`;
                const art = s.id === "rest" ? s.logo : s.id;
                const full = !!art && art in FULL;
                return (
                    <button type="button" key={s.id} className="station" onClick={() => onStation(s.id)}
                        data-on={s.on || undefined} data-frozen={s.frozen || undefined} title={s.name}
                        aria-label={`${s.name}: ${s.status.toLowerCase()}. Открыть в «Программах»`}
                        style={{ left: l.tileX - 8, top: b.y - l.tile / 2 - 5, width: l.tile + l.labelW + 26, height: l.tile + 10 }}>
                        <span className="st-tile" data-art={full ? "full" : art ? "mark" : undefined} data-settle={s.on ? distance : undefined}
                            style={{ width: l.tile, height: l.tile, background: full ? FULL[art] : undefined, ["--ring" as string]: `${l.ring}px`, transitionDelay: delay }}>
                            {s.on && <i className="ring" data-at={distance} />}
                            {art ? <AppIcon id={art} icon={full ? icons[art] : undefined} size={l.tile} /> : <Ico d={I.proxy} />}
                            <span className="ice" aria-hidden style={{ transitionDelay: delay }}><Ico d={I.snow} /></span>
                        </span>
                    </button>
                );
            })}
        </Canvas>
    );
}

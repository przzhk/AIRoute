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
                return (
                    <button type="button" key={s.id} className="station" onClick={() => onStation(s.id)}
                        data-on={s.on || undefined} data-frozen={s.frozen || undefined} title={s.name}
                        aria-label={`${s.name}: ${s.status.toLowerCase()}. Открыть в «Программах»`}
                        style={{ left: l.tileX - 8, top: b.y - l.tile / 2 - 5, width: l.tile + l.labelW + 26, height: l.tile + 10 }}>
                        <span className="tile" data-settle={s.on ? Math.hypot(l.tileX - l.pcX, b.y - l.base) : undefined} style={{ width: l.tile, height: l.tile, ["--ring" as string]: `${l.ring}px`, transitionDelay: s.frozen ? undefined : `${i * 70}ms` }}>
                            {s.on && <i className="ring" data-at={Math.hypot(l.tileX - l.pcX, b.y - l.base)} />}
                            {s.id === "rest" ? <Ico d={I.proxy} /> : <AppIcon id={s.id} icon={icons[s.id]} size={Math.round(l.tile * 0.64)} />}
                            <span className="ice" aria-hidden style={{ transitionDelay: s.frozen ? undefined : `${i * 70}ms` }}><Ico d={I.snow} /></span>
                        </span>
                    </button>
                );
            })}
        </Canvas>
    );
}

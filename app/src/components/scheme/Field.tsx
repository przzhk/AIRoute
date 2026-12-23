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
    /** Без них станции и прокси не нажимаются. */
    onStation?: (id: Station["id"]) => void;
    onProxy?: () => void;
    quiet?: boolean;
    className?: string;
};

export function Field({ st, onToggle, onStation, onProxy, quiet, className }: Props) {
    const box = useRef<HTMLDivElement>(null);
    const capsules = useRef<HTMLDivElement>(null);
    const size = useSize(box);
    const icons = useAppIcons();
    const installed = useInstalled();
    const list = stationsOf(st, installed);
    const l = useMemo(() => (size ? layout(size.w, size.h, list.length) : null), [size, list.length]);
    useCapsules(capsules, l, list, st.link.phase === "online");

    return (
        <Canvas st={st} box={box} l={l} stations={list} onToggle={onToggle} onProxy={onProxy} className={className}
            labels={(l, copy) => <Labels st={st} l={l} stations={list} quiet={quiet} copy={copy} />}>
            <div className="caps" ref={capsules} aria-hidden />
            {l && list.map((s, i) => {
                const b = l.branches[i];
                const shown = {
                    className: "station",
                    "data-on": s.on || undefined,
                    "data-frozen": s.frozen || undefined,
                    title: s.name,
                    style: { left: l.tileX - 8, top: b.y - l.tile / 2 - 5, width: l.tile + (l.labelW ? l.labelW + 26 : 16), height: l.tile + 10 },
                };
                const delay = s.frozen ? undefined : `${i * 70}ms`;
                const tile = (
                    <span className="st-tile" data-settle={s.on ? Math.hypot(l.tileX - l.pcX, b.y - l.base) : undefined} style={{ width: l.tile, height: l.tile, ["--ring" as string]: `${l.ring}px`, transitionDelay: delay }}>
                        {s.on && <i className="ring" data-at={Math.hypot(l.tileX - l.pcX, b.y - l.base)} />}
                        {s.id === "rest" ? <Ico d={I.proxy} /> : <AppIcon id={s.id} icon={icons[s.id]} size={Math.round(l.tile * 0.64)} />}
                        <span className="ice" aria-hidden style={{ transitionDelay: delay }}><Ico d={I.snow} /></span>
                    </span>
                );
                const label = `${s.name}: ${s.status.toLowerCase()}`;
                return onStation
                    ? <button type="button" key={s.id} {...shown} onClick={() => onStation(s.id)} aria-label={`${label}. Открыть в «Программах»`}>{tile}</button>
                    : <span key={s.id} {...shown} role="img" aria-label={label}>{tile}</span>;
            })}
        </Canvas>
    );
}

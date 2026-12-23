import { useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { I, Ico } from "../components/Ico";
import { Mark } from "../components/Mark";
import { Tooltip } from "../components/Tooltip";
import { railStep } from "../lib/railKeys";
import { SECTIONS, sectionIndex, type Tab } from "./sections";

type Props = {
    tab: Tab;
    /** animate — нажали мышью; с клавиатуры разделы меняются без движения. */
    go: (tab: Tab, animate: boolean) => void;
    open: boolean;
    toggle: () => void;
    /** Версия новой программы, если она есть. */
    update: string | null;
    /** Последний переход сделан с клавиатуры: отметка тоже не едет. */
    instant: boolean;
};

const ROW = 44;

/** Где стоят пункты разделов: по этим местам ездит лаймовая отметка. */
function usePlaces(nav: { current: HTMLElement | null }, update: string | null, open: boolean) {
    const [places, setPlaces] = useState<{ tops: number[]; height: number; resized: boolean }>({ tops: [], height: 0, resized: false });
    useLayoutEffect(() => {
        const root = nav.current;
        if (!root) return;
        let height = root.clientHeight;
        const measure = () => {
            const tops = Array.from(root.querySelectorAll<HTMLElement>("[data-section]"), (b) => b.offsetTop);
            const resized = root.clientHeight !== height;
            height = root.clientHeight;
            setPlaces({ tops, height, resized });
        };
        measure();
        const ro = new ResizeObserver(measure);
        ro.observe(root);
        return () => ro.disconnect();
    }, [update, open]);
    return places;
}

export function Rail({ tab, go, open, toggle, update, instant }: Props) {
    const nav = useRef<HTMLElement>(null);
    const current = sectionIndex(tab);
    const { tops, height, resized } = usePlaces(nav, update, open);

    const arrows = (e: KeyboardEvent) => {
        const items = Array.from(nav.current!.querySelectorAll<HTMLButtonElement>("button"));
        const next = railStep(e.key, items.indexOf(e.target as HTMLButtonElement), items.length);
        if (next === null) return;
        e.preventDefault();
        items[next].focus();
    };

    const item = (i: number) => {
        const { id, label, icon } = SECTIONS[i];
        const mark = id === "settings" && update;
        return (
            <Tooltip key={id} label={label} hint={`Ctrl+${i + 1}`} disabled={open}>
                <button type="button" className="rail-item" data-section={id} aria-current={tab === id ? "page" : undefined}
                    aria-label={mark ? `${label}: есть версия ${update}` : undefined} tabIndex={tab === id ? 0 : -1}
                    onClick={(e) => go(id, e.detail > 0)}>
                    <Ico d={icon} />
                    <span className="rail-label">{label}</span>
                    {mark && <b className="rail-badge" />}
                </button>
            </Tooltip>
        );
    };

    // Копия пунктов чернилами поверх лаймового листа, обрезанного по текущему пункту: пока отметка едет,
    // значки перекрашиваются ровно по её краю, а не вспыхивают.
    const top = tops[current];
    const clip = top === undefined ? "inset(0 0 100% 0)"
        : `inset(${top}px calc(100% - 10px - var(--item-w)) ${height - top - ROW}px 10px round 12px)`;
    const overlay: ReactNode = tops.map((y, i) => (
        <span className="rail-item" key={SECTIONS[i].id} style={{ top: y }}>
            <Ico d={SECTIONS[i].icon} />
            <span className="rail-label">{SECTIONS[i].label}</span>
            {SECTIONS[i].id === "settings" && update && <b className="rail-badge" />}
        </span>
    ));

    return (
        <nav className="rail" ref={nav} data-open={open} aria-label="Разделы" onKeyDown={arrows} data-tauri-drag-region>
            <div className="rail-mark" data-tauri-drag-region>
                <Mark />
                <span aria-hidden={!open}>AIRoute</span>
            </div>
            {SECTIONS.slice(0, -1).map((_, i) => item(i))}
            <div className="rail-space" data-tauri-drag-region />
            {update && open && <button type="button" className="rail-update" onClick={(e) => go("settings", e.detail > 0)}>Есть версия {update}</button>}
            {item(SECTIONS.length - 1)}
            <Tooltip label="Развернуть меню" disabled={open}>
                <button type="button" className="rail-item rail-toggle" aria-label={open ? "Свернуть меню" : "Развернуть меню"} aria-expanded={open} onClick={toggle}>
                    <Ico d={open ? I.panelClose : I.panelOpen} />
                    <span className="rail-label">Свернуть</span>
                </button>
            </Tooltip>
            <div className="rail-active" aria-hidden="true" data-instant={instant || resized || undefined} style={{ clipPath: clip }}>{overlay}</div>
        </nav>
    );
}

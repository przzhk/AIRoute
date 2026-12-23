import { useLayoutEffect, useRef, useState } from "react";
import { DUR, EASE_OUT, reducedMotion } from "../lib/motion";
import { demoParam } from "./sections";

const read = () => (demoParam("rail") ?? localStorage.getItem("rail")) === "open";

/**
 * Раскрыто ли меню; выбор запоминается. Ширина меняется сразу, а страница (stage) чуть подъезжает,
 * пока само меню открывается обрезкой: раскладка считается один раз.
 */
export function useRail() {
    const [open, setOpen] = useState(read);
    const stage = useRef<HTMLDivElement>(null);
    const was = useRef(open);
    useLayoutEffect(() => {
        if (was.current === open) return;
        was.current = open;
        stage.current?.animate(
            [{ opacity: 0.5, transform: reducedMotion() ? "none" : `translateX(${open ? -16 : 16}px)` }, { opacity: 1, transform: "none" }],
            { duration: open ? DUR.open : DUR.close, easing: EASE_OUT });
    }, [open]);
    const toggle = () => {
        localStorage.setItem("rail", open ? "closed" : "open");
        setOpen(!open);
    };
    return { open, toggle, stage };
}

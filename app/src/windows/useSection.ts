import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { DUR, EASE_OUT, reducedMotion } from "../lib/motion";
import { sectionShortcut } from "../lib/railKeys";
import { firstTab, SECTIONS, sectionIndex, type Tab } from "./sections";

/**
 * Текущий раздел. Мышью: страница проявляется, приезжая на несколько пикселей с той стороны меню,
 * где стоит раздел. С клавиатуры (Ctrl+1 … Ctrl+4, Enter) — сразу, без движения.
 */
export function useSection(stage: RefObject<HTMLDivElement | null>, enabled: boolean) {
    const [{ tab, from, animate }, set] = useState<{ tab: Tab; from: number; animate: boolean }>(() => ({ tab: firstTab(), from: 0, animate: false }));
    const go = (next: Tab, move = true) => set((s) => (s.tab === next ? s : { tab: next, from: sectionIndex(s.tab), animate: move }));

    useEffect(() => {
        if (!enabled) return;
        const key = (e: KeyboardEvent) => {
            const n = sectionShortcut(e, SECTIONS.length);
            if (n === null || document.querySelector("dialog[open]")) return;
            e.preventDefault();
            go(SECTIONS[n].id, false);
        };
        addEventListener("keydown", key);
        return () => removeEventListener("keydown", key);
    }, [enabled]);

    useEffect(() => { history.replaceState(history.state, "", `#${tab}`); }, [tab]);

    const running = useRef<Animation>(undefined);
    useLayoutEffect(() => {
        running.current?.cancel();
        if (!animate) return;
        const y = sectionIndex(tab) > from ? 10 : -10;
        running.current = stage.current?.animate(
            [{ opacity: 0, transform: reducedMotion() ? "none" : `translateY(${y}px)` }, { opacity: 1, transform: "none" }],
            { duration: DUR.page, easing: EASE_OUT });
    }, [tab]);

    return { tab, go, instant: !animate };
}

import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { warmup } from "../lib/warmup";

const warm = warmup(() => performance.now());

type Side = "right" | "bottom" | "top";
type Props = {
    /** Что написать. Доступное имя кнопке даёт она сама (aria-label или текст): подсказка только для глаз. */
    label: ReactNode;
    /** Приглушённое продолжение: сочетание клавиш. */
    hint?: string;
    side?: Side;
    disabled?: boolean;
    children: ReactNode;
};

type Shown = { rect: DOMRect; instant: boolean };

/** Подсказка у элемента: первая с задержкой, соседние сразу. Обёртка не меняет раскладку (display: contents). */
export function Tooltip({ label, hint, side = "right", disabled, children }: Props) {
    const [shown, setShown] = useState<Shown | null>(null);
    const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
    const tip = useRef<HTMLDivElement>(null);
    const id = useId();
    const open = !!shown && !disabled;

    const hide = () => {
        clearTimeout(timer.current);
        setShown(null);
    };
    const show = (anchor: Element | null, now = false) => {
        clearTimeout(timer.current);
        if (disabled || !anchor) return;
        const delay = now ? 0 : warm.delay();
        const open = () => setShown({ rect: anchor.getBoundingClientRect(), instant: delay === 0 });
        if (delay) timer.current = setTimeout(open, delay);
        else open();
    };
    useEffect(() => () => clearTimeout(timer.current), []);
    useEffect(() => { if (disabled) hide(); }, [disabled]);
    useEffect(() => {
        if (!open) return;
        warm.shown();
        const key = (e: KeyboardEvent) => e.key === "Escape" && hide();
        addEventListener("keydown", key);
        addEventListener("scroll", hide, true);
        addEventListener("blur", hide);
        return () => {
            warm.hidden();
            removeEventListener("keydown", key);
            removeEventListener("scroll", hide, true);
            removeEventListener("blur", hide);
        };
    }, [open]);

    // ставится по элементу и не выходит за край окна
    useLayoutEffect(() => {
        const el = tip.current;
        if (!el || !shown) return;
        const r = shown.rect;
        const w = el.offsetWidth, h = el.offsetHeight, gap = 10;
        const x = side === "right" ? r.right + gap : r.left + r.width / 2 - w / 2;
        const y = side === "right" ? r.top + r.height / 2 - h / 2 : side === "bottom" ? r.bottom + gap - 2 : r.top - h - gap + 2;
        el.style.left = `${Math.round(Math.max(6, Math.min(x, innerWidth - w - 6)))}px`;
        el.style.top = `${Math.round(Math.max(6, Math.min(y, innerHeight - h - 6)))}px`;
    }, [shown, side, label]);

    return (
        <span className="tip-anchor"
            onPointerEnter={(e) => e.pointerType !== "touch" && show(e.currentTarget.firstElementChild)}
            onPointerLeave={hide}
            onPointerDown={hide}
            onFocus={(e) => (e.target as Element).matches(":focus-visible") && show(e.target as Element, true)}
            onBlur={hide}>
            {children}
            {open && createPortal(
                <div ref={tip} id={id} role="tooltip" className={`tip ${side}`} data-instant={shown.instant || undefined}>
                    {label}{hint && <kbd>{hint}</kbd>}
                </div>, document.body)}
        </span>
    );
}

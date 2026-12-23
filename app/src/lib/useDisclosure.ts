import { useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { DUR, EASE_OUT, reducedMotion, revealed } from "./motion";

type Run = { opening: boolean; from: number; body: Animation; others: Animation[] };

/** Всё, что стоит ниже блока до конца прокручиваемой страницы: оно должно ехать вслед за раскрытием. */
function below(el: Element) {
    const list: Element[] = [];
    for (let node: Element | null = el; node && !node.classList.contains("page"); node = node.parentElement) {
        for (let s = node.nextElementSibling; s; s = s.nextElementSibling) if (s.tagName !== "DIALOG") list.push(s);
    }
    return list;
}

/**
 * Раскрытие без анимации высоты: место меняется сразу, содержимое открывается обрезкой,
 * а то, что ниже, доезжает сдвигом. Нажатие посреди движения разворачивает его с того же места.
 * Отдаёт ref на раскрываемый блок и mounted — пока он true, блок должен быть в разметке.
 */
export function useDisclosure(open: boolean) {
    const ref = useRef<HTMLDivElement>(null);
    const [mounted, setMounted] = useState(open);
    const was = useRef(open);
    const run = useRef<Run | null>(null);
    if (open && !mounted) setMounted(true);

    useLayoutEffect(() => {
        if (was.current === open) return;
        was.current = open;
        const el = ref.current;
        if (!el) return;

        // на какой доле раскрытия застало нажатие
        let from = open ? 0 : 1;
        const prev = run.current;
        if (prev) {
            const p = prev.body.effect?.getComputedTiming().progress ?? 1;
            from = revealed(prev.opening, prev.from, p);
            prev.body.cancel();
            prev.others.forEach((a) => a.cancel());
        }

        const to = open ? 1 : 0;
        const timing: KeyframeAnimationOptions = { duration: open ? DUR.open : DUR.close, easing: EASE_OUT, fill: "both" };
        const still = reducedMotion();
        const height = el.offsetHeight;
        const shown = (f: number): Keyframe => (still ? { opacity: f } : { clipPath: `inset(0 0 ${(1 - f) * 100}% 0)`, opacity: 0.4 + 0.6 * f });
        const body = el.animate([shown(from), shown(to)], timing);
        const others = still ? [] : below(el).map((s) =>
            s.animate([{ transform: `translateY(${(from - 1) * height}px)` }, { transform: `translateY(${(to - 1) * height}px)` }], timing));
        run.current = { opening: open, from, body, others };
        body.onfinish = () => {
            run.current = null;
            // сначала убрать блок, потом снять движение: иначе он мигнёт целиком на один кадр
            if (!open) flushSync(() => setMounted(false));
            body.cancel();
            others.forEach((a) => a.cancel());
        };
    }, [open]);

    return { ref, mounted };
}

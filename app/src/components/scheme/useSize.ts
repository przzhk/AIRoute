// Размер поля в пикселях: по нему считается вся схема.
import { type RefObject, useLayoutEffect, useState } from "react";
import { flushSync } from "react-dom";

type Size = { w: number; h: number };

export function useSize(ref: RefObject<HTMLElement | null>) {
    const [size, setSize] = useState<Size | null>(null);
    useLayoutEffect(() => {
        const el = ref.current!;
        const read = () => setSize((prev) => (prev && prev.w === el.clientWidth && prev.h === el.clientHeight ? prev : { w: el.clientWidth, h: el.clientHeight }));
        read();
        // в тот же кадр: иначе после смены ширины один кадр нарисован по старым размерам
        const observer = new ResizeObserver(() => flushSync(read));
        observer.observe(el);
        return () => observer.disconnect();
    }, []);
    return size;
}

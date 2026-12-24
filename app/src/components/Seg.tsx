import { useLayoutEffect, useRef, useState } from "react";

/**
 * Выбор одного из нескольких значений. Отметка выбранного — копия всего ряда в цвете выбора,
 * обрезанная по выбранной кнопке: при переходе подписи перекрашиваются ровно по краю отметки.
 */
export function Seg<T extends string | number>({ value, options, onChange, label }: { value: T; options: [T, string][]; onChange: (v: T) => void; label: string }) {
    const box = useRef<HTMLDivElement>(null);
    const [clip, setClip] = useState<string | null>(null);
    const index = options.findIndex(([v]) => v === value);
    useLayoutEffect(() => {
        const root = box.current;
        if (!root) return;
        const measure = () => {
            const b = root.querySelectorAll("button")[index];
            if (!b) return setClip("inset(0 100% 0 0)");
            const right = root.clientWidth - b.offsetLeft - b.offsetWidth;
            setClip(`inset(${b.offsetTop}px ${right}px ${root.clientHeight - b.offsetTop - b.offsetHeight}px ${b.offsetLeft}px round 7px)`);
        };
        measure();
        // ширина меняется, когда приезжает шрифт или сужается окно
        const ro = new ResizeObserver(measure);
        ro.observe(root);
        return () => ro.disconnect();
    }, [index, options.length]);
    return (
        <div className="seg" role="group" aria-label={label} ref={box}>
            {options.map(([v, l]) => (
                <button type="button" key={String(v)} aria-pressed={v === value} onClick={() => v !== value && onChange(v)}>{l}</button>
            ))}
            {clip && (
                <div className="seg-on" aria-hidden="true" style={{ clipPath: clip }}>
                    {options.map(([v, l]) => <span key={String(v)}>{l}</span>)}
                </div>
            )}
        </div>
    );
}

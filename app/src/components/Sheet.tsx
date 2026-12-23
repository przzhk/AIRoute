import { useEffect, useId, useRef, type ReactNode } from "react";

/** Откуда нажали: окно выезжает чуть с той стороны. Вектор от середины экрана, ужатый до нескольких пикселей. */
function origin(el: Element | null) {
    if (!el || el === document.body) return ["0px", "0px"];
    const r = el.getBoundingClientRect();
    const pull = (d: number) => `${Math.round(Math.max(-48, Math.min(48, d * 0.14)))}px`;
    return [pull(r.left + r.width / 2 - innerWidth / 2), pull(r.top + r.height / 2 - innerHeight / 2)];
}

/** Окно поверх программы. Esc, возврат фокуса и блокировку фона даёт сам <dialog>. */
export function Sheet({ open, onClose, title, children }: { open: boolean; onClose: () => void; title: string; children: ReactNode }) {
    const ref = useRef<HTMLDialogElement>(null);
    const id = useId();
    useEffect(() => {
        const d = ref.current;
        if (!d) return;
        if (open && !d.open) {
            const [x, y] = origin(document.activeElement);
            d.style.setProperty("--from-x", x);
            d.style.setProperty("--from-y", y);
            d.showModal();
        }
        if (!open && d.open) d.close();
    }, [open]);
    return (
        <dialog ref={ref} className="sheet" aria-labelledby={id} onClose={onClose} onClick={(e) => e.target === ref.current && onClose()}>
            <div className="sheet-in"><h2 id={id}>{title}</h2>{children}</div>
        </dialog>
    );
}

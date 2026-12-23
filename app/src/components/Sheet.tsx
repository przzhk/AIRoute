import { useEffect, useId, useRef, type ReactNode } from "react";

/** Окно поверх программы. Esc, возврат фокуса и блокировку фона даёт сам <dialog>. */
export function Sheet({ open, onClose, title, children }: { open: boolean; onClose: () => void; title: string; children: ReactNode }) {
    const ref = useRef<HTMLDialogElement>(null);
    const id = useId();
    useEffect(() => {
        if (open && !ref.current?.open) ref.current?.showModal();
        if (!open && ref.current?.open) ref.current.close();
    }, [open]);
    return (
        <dialog ref={ref} className="sheet" aria-labelledby={id} onClose={onClose} onClick={(e) => e.target === ref.current && onClose()}>
            <div className="sheet-in"><h2 id={id}>{title}</h2>{children}</div>
        </dialog>
    );
}

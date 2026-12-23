import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { I, Ico } from "./Ico";
import { onToast, type ToastItem } from "./toast";

/**
 * Сообщения внизу окна. Не оборачивать в memo: когда мастер закрывается, они переезжают ниже плавно
 * только потому, что перерисовываются вместе с окном.
 */
export function Toasts() {
    const [list, setList] = useState<ToastItem[]>([]);
    useEffect(() => {
        let n = 0;
        onToast((t) => {
            const id = ++n;
            setList((l) => [...l.slice(-2), { ...t, id }]);
            setTimeout(() => setList((l) => l.filter((x) => x.id !== id)), t.kind === "err" ? 8000 : 4500);
        });
    }, []);
    const dismiss = (id: number) => setList((l) => l.filter((x) => x.id !== id));
    return (
        <div className="toasts" role="status">
            <AnimatePresence mode="popLayout">
                {list.map((t) => (
                    <motion.button type="button" key={t.id} className={`toast ${t.kind}`} layout="position" title="Скрыть"
                        initial={{ opacity: 0, y: 16 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: 8, transition: { duration: 0.15 } }}
                        transition={{ duration: 0.3, ease: [0.23, 1, 0.32, 1] }}
                        onClick={() => dismiss(t.id)}>
                        <Ico d={t.kind === "err" ? I.alert : I.check} /><span>{t.text}</span>
                    </motion.button>
                ))}
            </AnimatePresence>
        </div>
    );
}

import { useId, type ReactNode } from "react";

/** Часть раскрытой строки: название, действие справа и пояснение под ним. */
export function Block({ title, action, children }: { title: string; action?: ReactNode; children?: ReactNode }) {
    const id = useId();
    return (
        <section className="block" aria-labelledby={id}>
            <div className="block-head"><h3 id={id}>{title}</h3>{action}</div>
            {children}
        </section>
    );
}

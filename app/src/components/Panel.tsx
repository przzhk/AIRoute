import { useId, type HTMLAttributes, type ReactNode } from "react";

type Props = Omit<HTMLAttributes<HTMLElement>, "title"> & {
    title?: ReactNode;
    /** Кнопка или слово состояния справа от названия. */
    action?: ReactNode;
    /** Внутренние поля: для текста и форм. Строкам (Row) они не нужны. */
    pad?: boolean;
};

export function Panel({ title, action, pad, className, children, ...rest }: Props) {
    const id = useId();
    return (
        <section {...rest} className={["panel", pad ? "pad" : "", className].filter(Boolean).join(" ")} aria-labelledby={title ? id : undefined}>
            {title && <header className="panel-head"><h2 id={id}>{title}</h2>{action}</header>}
            {children}
        </section>
    );
}

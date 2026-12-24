import type { FormEvent, ReactNode } from "react";

type Props = {
    title?: string;
    text?: string;
    /** Своя шапка шага вместо заголовка и пояснения: поле со схемой на последнем шаге. */
    hero?: ReactNode;
    children: ReactNode;
    actions: ReactNode;
    onSubmit: () => void;
    back?: () => void;
};

/** Один шаг мастера: заголовок, содержимое и ряд кнопок внизу. Enter нажимает главную. */
export function Screen({ title, text, hero, children, actions, onSubmit, back }: Props) {
    return (
        <form className="setup-screen" onSubmit={(e: FormEvent) => { e.preventDefault(); onSubmit(); }}>
            <div className="setup-body">
                {hero ?? <header><h1 tabIndex={-1}>{title}</h1><p className="lead">{text}</p></header>}
                {children}
            </div>
            <div className="setup-actions">{back && <button type="button" className="btn ghost back" onClick={back}>Назад</button>}{actions}</div>
        </form>
    );
}

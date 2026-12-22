import type { FormEvent, ReactNode } from "react";

type Props = { title: string; text: string; children: ReactNode; actions: ReactNode; onSubmit: () => void; back?: () => void };

/** Один шаг мастера: заголовок, содержимое и ряд кнопок внизу. Enter нажимает главную. */
export function Screen({ title, text, children, actions, onSubmit, back }: Props) {
    return (
        <form className="setup-screen" onSubmit={(e: FormEvent) => { e.preventDefault(); onSubmit(); }}>
            <div className="setup-body"><h1 tabIndex={-1}>{title}</h1><p className="lead">{text}</p>{children}</div>
            <div className="setup-actions">{back && <button type="button" className="btn back" onClick={back}>Назад</button>}{actions}</div>
        </form>
    );
}

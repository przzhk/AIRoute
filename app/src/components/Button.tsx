import type { ButtonHTMLAttributes, ReactNode } from "react";

type Props = ButtonHTMLAttributes<HTMLButtonElement> & {
    /** primary — главное действие (лайм), ink — кнопка на цветном поле, ghost — без подложки. */
    variant?: "default" | "primary" | "danger" | "ghost" | "ink";
    size?: "s" | "m" | "l";
    /** Идёт работа: вместо надписи крутится кольцо, ширина не меняется, повторно нажать нельзя. */
    busy?: boolean;
    icon?: ReactNode;
};

const SIZE = { s: "s", m: "", l: "big" } as const;

export function Button({ variant = "default", size = "m", busy, icon, className, children, disabled, type = "button", ...rest }: Props) {
    const cls = ["btn", variant === "default" ? "" : variant, SIZE[size], className].filter(Boolean).join(" ");
    return (
        <button {...rest} type={type} className={cls} disabled={disabled || busy} aria-busy={busy || undefined}>
            <span className="btn-label">{icon}{children}</span>
            {busy && <span className="spin" aria-hidden="true" />}
        </button>
    );
}

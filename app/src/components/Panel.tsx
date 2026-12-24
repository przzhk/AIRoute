import type { HTMLAttributes } from "react";

type Props = HTMLAttributes<HTMLElement> & {
    /** Внутренние поля: для текста и форм. Строкам (Row) они не нужны. */
    pad?: boolean;
};

export function Panel({ pad, className, children, ...rest }: Props) {
    return (
        <section {...rest} className={["panel", pad ? "pad" : "", className].filter(Boolean).join(" ")}>
            {children}
        </section>
    );
}

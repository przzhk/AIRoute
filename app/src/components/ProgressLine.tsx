type Props = {
    /** 0–100; null, пока сколько осталось неизвестно. */
    percent: number | null;
    /** Что идёт, для чтения с экрана. Видимую подпись ставит тот, кто показывает ход. */
    label: string;
    done?: boolean;
    className?: string;
};

/** Ход установки и загрузки: линия того же рисунка, что и на схеме. Наполняется обрезкой, без смены размеров. */
export function ProgressLine({ percent, label, done, className }: Props) {
    const p = done ? 100 : percent === null ? null : Math.max(0, Math.min(100, percent));
    return (
        <div className={["progress", p === null ? "wait" : "", done ? "done" : "", className].filter(Boolean).join(" ")}
            role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={p === null ? undefined : Math.round(p)}>
            <i style={p === null ? undefined : { clipPath: `inset(0 ${100 - p}% 0 0 round 4px)` }} />
        </div>
    );
}

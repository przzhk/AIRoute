import { useState } from "react";
import { parseBounded } from "../lib/number";

type Props = {
    /** null — своё значение ещё не задано. */
    value: number | null;
    min: number;
    max: number;
    /** Вызывается по Enter, стрелкам и уходу из поля, только с числом в границах. */
    onCommit: (value: number) => void;
    label: string;
    suffix?: string;
    placeholder?: string;
    disabled?: boolean;
    /** Что сказать, если набрано не то. С этой подписью неверное не сохраняется, а остаётся в поле. */
    invalidText?: string;
};

export function NumberField({ value, min, max, onCommit, label, suffix, placeholder, disabled, invalidText }: Props) {
    // пока человек печатает, поле живёт своим текстом; null — показывает значение из программы
    const [draft, setDraft] = useState<string | null>(null);
    const text = draft ?? (value === null ? "" : String(value));
    const parsed = parseBounded(text, min, max);
    const wrong = draft !== null && draft.trim() !== "" && !parsed?.inRange;
    const commit = (given?: number) => {
        if (given === undefined && invalidText && wrong) return;
        const next = given ?? parsed?.value;
        setDraft(null);
        if (next !== undefined && next !== value) onCommit(next);
    };
    return (
        <>
            <label className={`num ${disabled ? "off" : ""}`}>
                <input className="num-in" inputMode="numeric" autoComplete="off" aria-label={label} aria-invalid={wrong || undefined}
                    title={`От ${min} до ${max}`} value={text} placeholder={placeholder} disabled={disabled} size={String(max).length}
                    onChange={(e) => setDraft(e.target.value)}
                    onBlur={() => draft !== null && commit()}
                    onKeyDown={(e) => {
                        if (e.key === "Enter") commit();
                        else if (e.key === "Escape" && draft !== null) { e.preventDefault(); setDraft(null); }
                        else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
                            e.preventDefault();
                            const step = e.key === "ArrowUp" ? 1 : -1;
                            commit(Math.min(max, Math.max(min, (parsed?.value ?? min - step) + step)));
                        }
                    }} />
                {suffix && <span>{suffix}</span>}
            </label>
            {invalidText && wrong && <span className="num-err" role="alert">{invalidText}</span>}
        </>
    );
}

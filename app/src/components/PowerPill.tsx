type Props = {
    on: boolean;
    onToggle: () => void;
    disabled?: boolean;
    /** Что включает переключатель, для чтения с экрана. Подпись рядом пишет тот, кто его ставит. */
    label?: string;
    /** m — 92×48, в него входит линия схемы; l — крупный, для мастера настройки. */
    size?: "m" | "l";
    className?: string;
};

/**
 * Главный выключатель: плашка, в которую входит линия. Цвета берёт из переменных --pill-*,
 * поэтому на цветном поле он чернильный с бегунком цвета поля, а на тёмной панели лаймовый.
 */
export function PowerPill({ on, onToggle, disabled, label = "Прокси для программ", size = "m", className }: Props) {
    return (
        <button type="button" role="switch" aria-checked={on} aria-label={label} disabled={disabled}
            className={["pill", size === "l" ? "l" : "", className].filter(Boolean).join(" ")} onClick={onToggle}>
            <i />
        </button>
    );
}

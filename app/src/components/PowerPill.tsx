type Props = {
    on: boolean;
    onToggle: () => void;
    /** Что включает переключатель, для чтения с экрана. Подпись рядом пишет тот, кто его ставит. */
    label: string;
};

/**
 * Главный выключатель: плашка, в которую входит линия. Цвета берёт из переменных --pill-*,
 * поэтому на цветном поле он чернильный с бегунком цвета поля, а на тёмной панели лаймовый.
 */
export function PowerPill({ on, onToggle, label }: Props) {
    return (
        <button type="button" role="switch" aria-checked={on} aria-label={label} className="pill" onClick={onToggle}>
            <i />
        </button>
    );
}

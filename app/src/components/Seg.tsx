/** Выбор одного из нескольких значений. */
export function Seg<T extends string | number>({ value, options, onChange, label }: { value: T; options: [T, string][]; onChange: (v: T) => void; label: string }) {
    return (
        <div className="seg" role="group" aria-label={label}>
            {options.map(([v, l]) => (
                <button type="button" key={String(v)} aria-pressed={v === value} onClick={() => v !== value && onChange(v)}>{l}</button>
            ))}
        </div>
    );
}

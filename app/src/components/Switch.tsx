/** Маленький переключатель для строк настроек и программ. Главный выключатель — PowerPill. */
export function Switch({ on, onChange, disabled, label }: { on: boolean; onChange: (v: boolean) => void; disabled?: boolean; label: string }) {
    return <button type="button" role="switch" className="sw" aria-label={label} aria-checked={on} disabled={disabled} onClick={() => onChange(!on)} />;
}

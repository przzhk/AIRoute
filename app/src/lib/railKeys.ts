/** Куда переводит фокус клавиша в вертикальном меню из count пунктов; null, если клавиша не наша. */
export function railStep(key: string, index: number, count: number): number | null {
    if (!count) return null;
    switch (key) {
        case "ArrowDown": return (index + 1) % count;
        case "ArrowUp": return (index - 1 + count) % count;
        case "Home": return 0;
        case "End": return count - 1;
        default: return null;
    }
}

type Press = { code: string; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean };

/** Ctrl+1 … Ctrl+count открывают разделы; отвечает номером раздела с нуля. */
export function sectionShortcut(e: Press, count: number): number | null {
    if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return null;
    const m = /^(?:Digit|Numpad)([1-9])$/.exec(e.code);
    const n = m ? Number(m[1]) - 1 : -1;
    return n >= 0 && n < count ? n : null;
}

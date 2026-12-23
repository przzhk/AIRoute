// Пока окно скрыто, движения стоят: стили видят data-hidden и останавливают все анимации.
export function watchVisibility() {
    const mark = () => document.documentElement.toggleAttribute("data-hidden", document.hidden);
    document.addEventListener("visibilitychange", mark);
    mark();
}

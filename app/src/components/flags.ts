// Флаги всех стран — треть всего кода окна, а нужен из них один. Они приезжают отдельным куском
// готовыми строками SVG (собирает flags-plugin.ts из тех же рисунков country-flag-icons).
let markup: Record<string, string> = {};

/** Состояние программы ждёт этого, чтобы флаг был на месте с первого кадра. Не приехали — будет глобус. */
export const flagsReady = import("virtual:flags").then((m) => { markup = m.default; }).catch(() => {});

const escape = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** SVG флага с подсказкой-названием или undefined, если такой страны нет. */
export function flagSvg(code: string, title: string) {
    const svg = markup[code?.toUpperCase()];
    if (!svg || !title) return svg;
    // первым ребёнком <svg>, как это делали компоненты флагов
    const at = svg.indexOf(">") + 1;
    return `${svg.slice(0, at)}<title>${escape(title)}</title>${svg.slice(at)}`;
}

// Виртуальный модуль virtual:flags: все флаги country-flag-icons готовыми строками SVG.
// Рисуются при сборке из тех же React-компонентов, поэтому разметка в окне та же, что давали они сами,
// а в код окна не попадают 265 функций. (Строки из country-flag-icons/string отличаются от компонентов.)
import * as Flags from "country-flag-icons/react/3x2";
import { createElement, type FunctionComponent } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import type { Plugin } from "vite";

const ID = "virtual:flags";

function markup() {
    const flags = Object.entries(Flags as unknown as Record<string, FunctionComponent>).filter(([code]) => /^[A-Z]/.test(code));
    return Object.fromEntries(flags.map(([code, flag]) => {
        const svg = renderToStaticMarkup(createElement(flag));
        // CSP окна не пускает атрибуты style из готовой разметки: такой флаг потерял бы цвета
        if (!svg.startsWith("<svg ") || svg.includes("style=")) throw new Error(`Флаг ${code}: разметку нельзя вставить в окно`);
        return [code, svg];
    }));
}

export const flags = (): Plugin => ({
    name: "airoute-flags",
    resolveId: (id) => (id === ID ? "\0" + ID : undefined),
    load: (id) => (id === "\0" + ID ? `export default JSON.parse(${JSON.stringify(JSON.stringify(markup()))})` : undefined),
});

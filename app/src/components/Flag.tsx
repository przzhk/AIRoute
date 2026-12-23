import { useMemo } from "react";
import { countryName } from "../lib/format";
import { flagSvg } from "./flags";
import { I, Ico } from "./Ico";

export function Flag({ code, size = 40 }: { code: string; size?: number }) {
    // тот же объект, пока страна та же: иначе React вставляет разметку заново при каждой перерисовке
    const html = useMemo(() => {
        const svg = flagSvg(code, countryName(code));
        return svg ? { __html: svg } : null;
    }, [code]);
    const style = { width: size, height: size };
    return html
        ? <span key="flag" className="flag" style={style} dangerouslySetInnerHTML={html} />
        : <span key="none" className="flag none" style={style}><Ico d={I.proxy} /></span>;
}

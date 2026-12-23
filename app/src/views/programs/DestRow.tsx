import type { ReactNode } from "react";
import { AppIcon } from "../../components/AppIcon";
import { I, Ico } from "../../components/Ico";
import { Row } from "../../components/Row";
import { Switch } from "../../components/Switch";
import { fmtBytes } from "../../lib/format";
import { setOption } from "../../lib/run";
import type { Verdict } from "../../lib/verdict";
import type { Dest } from "./dests";

type Props = {
    dest: Dest;
    verdict: Verdict;
    chosen: boolean;
    bytes: number;
    icon?: string;
    size?: number;
    /** Что ещё стоит сказать в свёрнутой строке. */
    note?: ReactNode;
    /** Программы нет на этом компьютере. */
    absent?: boolean;
    /** Раскрыта сразу: сюда пришли по станции со схемы. */
    open?: boolean;
    children: ReactNode;
};

/** Строка списка: значок, название, куда идёт, сколько прошло и переключатель. Всё остальное внутри. */
export function DestRow({ dest, verdict: v, chosen, bytes, icon, size = 40, note, absent, open, children }: Props) {
    const lead = (
        <span className={absent ? "dest-ico absent" : "dest-ico"}>
            <AppIcon id={dest.id} icon={icon} size={size} />
            {v.tone === "frost" && <span className="frost-mark"><Ico d={I.snow} /></span>}
        </span>
    );
    const desc = (
        <>
            <span className={`st st-${v.tone}`}>{v.word}</span>
            {v.why && <span>, {v.why}</span>}
            {note && <span className="note">{note}</span>}
        </>
    );
    return (
        <Row className={open ? "dest wanted" : "dest"} defaultOpen={open} lead={lead} title={<span className="clip" title={dest.name}>{dest.name}</span>} desc={desc} details={<div className="dest-body">{children}</div>}>
            <span className="dest-traffic" title="Трафик с запуска AIRoute">{bytes > 0 ? fmtBytes(bytes) : ""}</span>
            <Switch label={`${dest.name} через прокси`} on={chosen} onChange={(value) => setOption(dest.option, value)} />
        </Row>
    );
}

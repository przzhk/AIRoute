import type { CheckItem } from "../ipc/types";
import { countryName } from "../lib/format";
import { I, Ico } from "./Ico";

const ICONS = { ok: I.check, warn: I.alert, fail: I.x };

export function CheckList({ items }: { items: CheckItem[] }) {
    return (
        <ul className="checks">
            {items.map((c) => (
                <li key={c.id}>
                    <span className={`ck ${c.status}`}><Ico d={ICONS[c.status]} /></span>
                    <span className="nm">{c.name}</span>
                    <span className="tx">{c.id === "country" && c.status === "ok" ? countryName(c.text.slice(0, 2)) : c.text}</span>
                    <span className="ms">{c.ms != null ? `${c.ms} мс` : ""}</span>
                </li>
            ))}
        </ul>
    );
}

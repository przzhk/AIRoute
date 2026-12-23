import { ask } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { I, Ico } from "../components/Ico";
import { api } from "../ipc/api";
import type { ProxyView } from "../ipc/types";
import { run } from "../lib/run";

/** Замер связи с прокси: идёт, миллисекунды или null, если связи нет. */
export type Ping = number | null | "…";

type Props = {
    proxy: ProxyView;
    index: number;
    last: boolean;
    failover: boolean;
    ping: Ping | undefined;
    onPing: () => void;
};

function ProxyName({ proxy: p, index, failover }: { proxy: ProxyView; index: number; failover: boolean }) {
    return (
        <div className="t">{p.name}
            <span className={`st ${p.active ? "st-on" : "st-idle"}`}>{p.active ? "используется" : failover ? `запасной ${index}` : ""}</span>
            {p.incomplete && <span className="st st-direct" title="Настройки загружены без паролей">нужен пароль, добавьте заново</span>}
        </div>
    );
}

export function ProxyRow({ proxy: p, index, last, failover, ping, onPing }: Props) {
    /** Набираемое новое название; null, пока строка не переименовывается. */
    const [name, setName] = useState<string | null>(null);
    const rename = () => {
        setName(null);
        if (name?.trim() && name !== p.name) run(api.updateProxy(p.id, "", name));
    };
    const remove = async () => {
        if (await ask(`Удалить прокси «${p.name}»?`, { title: "AIRoute", kind: "warning" })) run(api.removeProxy(p.id));
    };

    return (
        <div className="row">
            <button className="radio" role="radio" aria-checked={p.active} aria-label={`Использовать «${p.name}»`} title="Использовать этот прокси"
                onClick={() => !p.active && run(api.setActive(p.id))} />
            <div className="grow">
                {name !== null ? (
                    <input className="input" aria-label="Название прокси" autoFocus value={name} onChange={(e) => setName(e.target.value)} onBlur={rename}
                        onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") setName(null); }} />
                ) : <ProxyName proxy={p} index={index} failover={failover} />}
                <div className="d mono clip">{p.display}</div>
            </div>
            <span className="pping">{ping === "…" ? <span className="spin" /> : ping === null ? <span className="bad">нет связи</span> : ping !== undefined ? `${ping} мс` : null}</span>
            <div className="icons">
                <button className="ib" title="Проверить связь" aria-label="Проверить связь" onClick={onPing}><Ico d={I.gauge} /></button>
                <button className="ib" title="Переименовать" aria-label="Переименовать" onClick={() => setName(p.name)}><Ico d={I.pen} /></button>
                <button className="ib" title="Выше" aria-label="Выше" disabled={index === 0} onClick={() => run(api.moveProxy(p.id, true))}><Ico d={I.up} /></button>
                <button className="ib" title="Ниже" aria-label="Ниже" disabled={last} onClick={() => run(api.moveProxy(p.id, false))}><Ico d={I.down} /></button>
                <button className="ib del" title="Удалить" aria-label="Удалить" onClick={remove}><Ico d={I.x} /></button>
            </div>
        </div>
    );
}

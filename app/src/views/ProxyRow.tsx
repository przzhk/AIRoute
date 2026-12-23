import { ask } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { Button } from "../components/Button";
import { I, Ico } from "../components/Ico";
import { api } from "../ipc/api";
import type { ProxyView, State } from "../ipc/types";
import { countryName } from "../lib/format";
import { run, toastError } from "../lib/run";
import { useClock } from "../store/clock";

/** Замер связи с прокси: идёт, миллисекунды или null, если связи нет. */
export type Ping = number | null | "…";

type Props = {
    st: State;
    proxy: ProxyView;
    index: number;
    last: boolean;
    /** Номер запасного; 0, если переход на запасные выключен или это рабочий прокси. */
    spare: number;
    ping: Ping | undefined;
    onPing: () => void;
};

/** Что сейчас с рабочим прокси: слова из состояния связи, а пока ждём — сколько до новой попытки. */
function LinkLine({ st }: { st: State }) {
    const { phase, nextTryAt, onBackup } = st.link;
    const left = useClock(() => (phase === "reconnecting" && nextTryAt ? Math.max(0, Math.ceil((nextTryAt - Date.now()) / 1000)) : null));
    const [tone, word, rest] = phase === "online" ? ["good", "Работает", st.country ? `выход: ${countryName(st.country)}` : ""]
        : phase === "off" ? ["idle", "AIRoute выключен", ""]
        : phase === "starting" || phase === "checking" ? ["idle", "Проверяем связь", ""]
        : phase === "reconnecting" ? ["warn", "Не отвечает", left ? `снова попробуем через ${left} с` : "пробуем снова"]
        : phase === "offline" ? ["warn", "Нет подключения к сети", ""]
        : ["danger", "Выход в закрытой стране", countryName(st.country)];
    return (
        <div className="px-state">
            <span><span className={`st st-${tone}`}>{word}</span>{rest && `, ${rest}`}</span>
            {(phase === "reconnecting" || phase === "offline") && <Button size="s" onClick={() => api.retryLink().catch(toastError)}>Проверить сейчас</Button>}
            {onBackup && <span className="px-note">Это запасной. Вернёмся к выбранному, когда он заработает.</span>}
        </div>
    );
}

export function ProxyRow({ st, proxy: p, index, last, spare, ping, onPing }: Props) {
    /** Набираемое новое название; null, пока строка не переименовывается. */
    const [name, setName] = useState<string | null>(null);
    const rename = () => {
        setName(null);
        if (name?.trim() && name !== p.name) run(api.updateProxy(p.id, "", name));
    };
    const remove = async () => {
        if (await ask(`Удалить прокси «${p.name}»?`, { title: "AIRoute", kind: "warning" })) run(api.removeProxy(p.id));
    };
    const tone = !p.active ? "" : `on ${st.link.phase}`;

    return (
        <li className={`px ${tone}`}>
            <button type="button" className="node" aria-pressed={p.active} aria-label={`Использовать «${p.name}»`} title={p.active ? "Этот прокси используется" : "Использовать этот прокси"}
                onClick={() => !p.active && run(api.setActive(p.id))}>{index + 1}</button>
            <div className="grow">
                {name !== null ? (
                    <input className="input" aria-label="Название прокси" autoFocus value={name} onChange={(e) => setName(e.target.value)} onBlur={rename}
                        onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") setName(null); }} />
                ) : (
                    <div className="px-name">
                        <span className="clip" title={p.name}>{p.name}</span>
                        {(p.active || spare > 0) && <span className="px-role">{p.active ? "используется" : `запасной ${spare}`}</span>}
                    </div>
                )}
                <div className="px-addr mono clip" title={p.display}>{p.scheme.toUpperCase()} {p.display}</div>
                {p.active && <LinkLine st={st} />}
                {p.incomplete && <div className="px-state warn">Настройки загружены без пароля. Удалите этот прокси и добавьте заново.</div>}
            </div>
            {/* место под замер есть только после проверки: без него названию достаётся больше */}
            {ping !== undefined && (
                <span className="pping" role="status">
                    {ping === "…" ? <span className="spin" /> : ping === null ? <span className="bad">нет связи</span> : `${ping} мс`}
                </span>
            )}
            <div className="icons">
                <button type="button" className="ib" title="Проверить связь" aria-label={`Проверить связь: ${p.name}`} onClick={onPing}><Ico d={I.gauge} /></button>
                <button type="button" className="ib" title="Переименовать" aria-label={`Переименовать: ${p.name}`} onClick={() => setName(p.name)}><Ico d={I.pen} /></button>
                <button type="button" className="ib" title="Выше" aria-label={`Выше: ${p.name}`} disabled={index === 0} onClick={() => run(api.moveProxy(p.id, true))}><Ico d={I.up} /></button>
                <button type="button" className="ib" title="Ниже" aria-label={`Ниже: ${p.name}`} disabled={last} onClick={() => run(api.moveProxy(p.id, false))}><Ico d={I.down} /></button>
                <button type="button" className="ib del" title="Удалить" aria-label={`Удалить: ${p.name}`} onClick={remove}><Ico d={I.x} /></button>
            </div>
        </li>
    );
}

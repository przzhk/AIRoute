import { Flag } from "../components/Flag";
import { Switch } from "../components/Switch";
import { Toasts } from "../components/Toasts";
import { api } from "../ipc/api";
import type { Result, State } from "../ipc/types";
import { countryName, quality } from "../lib/format";
import { toastError } from "../lib/run";
import { useTheme } from "../lib/useTheme";
import { publish, useAppState } from "../store/appState";
import { useLatency } from "../store/latency";

/** Без сообщений программы: в маленьком окне им не место, только ошибки. */
const apply = (action: Promise<Result>) => action.then((r) => publish(r.state)).catch(toastError);

function Latency({ last }: { last: number | null | undefined }) {
    const [cls, text] = quality(last);
    return <p>{last != null ? `Задержка ${last} мс` : "Задержка"}<span className={`st ${cls}`}>{text}</span></p>;
}

function Panel({ st }: { st: State }) {
    const points = useLatency();
    const active = st.proxies.find((p) => p.active);
    return (
        <main className="mini" data-tauri-drag-region>
            <div className="mini-top" data-tauri-drag-region>
                <h1 data-tauri-drag-region>{st.on ? "Включено" : "Выключено"}</h1>
                <Switch label="Прокси для программ" on={st.on} onChange={() => apply(api.set("togglePower", null))} />
            </div>
            <p>{active ? <><Flag code={st.country} size={18} />{countryName(st.country) || active.name}</> : "Прокси не добавлен"}</p>
            {active && <Latency last={points.length ? points[points.length - 1][1] : undefined} />}
            <div className="mini-foot">
                {st.proxies.length > 1 && (
                    <select className="input" aria-label="Активный прокси" value={st.active ?? ""} onChange={(e) => apply(api.setActive(e.target.value))}>
                        {st.proxies.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                    </select>
                )}
                <button className="btn" onClick={() => api.showMain()}>Открыть AIRoute</button>
            </div>
        </main>
    );
}

export default function Mini() {
    const st = useAppState();
    useTheme(st?.theme);
    if (!st) return null;
    return (
        <div className="win">
            <Panel st={st} />
            <Toasts />
        </div>
    );
}

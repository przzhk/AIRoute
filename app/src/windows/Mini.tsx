// Мини-окно: та же схема в одну линию — компьютер, выключатель, флаг и слово состояния.
import { useRef } from "react";
import { Button } from "../components/Button";
import { Canvas } from "../components/scheme/Canvas";
import { miniLayout } from "../components/scheme/geometry";
import { usePower } from "../components/scheme/usePower";
import { useSize } from "../components/scheme/useSize";
import { stateWord } from "../components/scheme/words";
import { Toasts } from "../components/Toasts";
import { api } from "../ipc/api";
import type { State } from "../ipc/types";
import { countryName } from "../lib/format";
import { toastError } from "../lib/run";
import { useTheme } from "../lib/useTheme";
import { publish, useAppState } from "../store/appState";
import { useLatency } from "../store/latency";

/** Без сообщений программы: в маленьком окне им не место, только ошибки. */
const choose = (id: string) => api.setActive(id).then((r) => publish(r.state)).catch(toastError);

function Under({ st }: { st: State }) {
    const points = useLatency();
    const last = points.length ? points[points.length - 1][1] : undefined;
    const active = st.proxies.find((p) => p.active);
    if (!active) return <p className="mini-line">Прокси не добавлен</p>;
    // страна выхода есть, только когда прокси действительно куда-то вышел; имя прокси видно в списке ниже
    const exit = st.link.phase === "online" || st.link.phase === "blocked" ? countryName(st.country) : "";
    return (
        <p className="mini-line">
            <span className="grow">{exit ? `Выход: ${exit}` : "Прокси"}</span>
            {st.link.phase === "online" && last != null && <span>{last} мс</span>}
        </p>
    );
}

function Panel({ st }: { st: State }) {
    const box = useRef<HTMLDivElement>(null);
    const size = useSize(box);
    const power = usePower(st);
    const word = stateWord(st.link.phase, st.country);
    return (
        <main className="mini" data-tauri-drag-region>
            <Canvas st={st} box={box} l={size && miniLayout(size.w, size.h)} stations={[]} onToggle={power.toggle} className="small"
                labels={(_, copy) => (
                    <div className="labels" aria-hidden={copy || undefined}>
                        <h1 className="mini-word" role={copy ? undefined : "status"} style={{ fontSize: word.length > 14 ? 18 : 24 }}>{word}</h1>
                    </div>
                )} />
            <Under st={st} />
            <div className="mini-foot">
                {st.proxies.length > 1 && (
                    <select className="input" aria-label="Активный прокси" value={st.active ?? ""} onChange={(e) => choose(e.target.value)}>
                        {st.proxies.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                    </select>
                )}
                <Button onClick={() => api.showMain()}>Открыть AIRoute</Button>
            </div>
            {power.sheet}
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

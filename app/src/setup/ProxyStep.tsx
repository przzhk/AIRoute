import { useEffect, useRef, useState } from "react";
import { Button } from "../components/Button";
import { I, Ico } from "../components/Ico";
import { Panel } from "../components/Panel";
import { ProxyFields } from "../components/ProxyFields";
import { useProxyDraft } from "../components/useProxyDraft";
import { api } from "../ipc/api";
import type { ProxyView, State } from "../ipc/types";
import { capitalize, errText } from "../lib/format";
import { run } from "../lib/run";
import { publish } from "../store/appState";
import { Screen } from "./Screen";

/** Причина отказа для человека: с заглавной буквы и без служебного кода Windows. */
const reason = (e: string) => capitalize(e.replace(/\s*\(os error \d+\)/g, "").trim().replace(/\.*$/, "."));

function SavedProxies({ proxies, onPick }: { proxies: ProxyView[]; onPick: (id: string) => void }) {
    return (
        <Panel>
            {proxies.map((p) => (
                <label key={p.id} className="row pick"><input type="radio" name="proxy" checked={p.active} onChange={() => onPick(p.id)} />
                    <span className="grow"><span className="t clip">{p.name}</span><span className="d mono clip">{p.display}</span></span></label>
            ))}
        </Panel>
    );
}

export function ProxyStep({ st, next }: { st: State; next: () => void }) {
    const draft = useProxyDraft();
    const [adding, setAdding] = useState(!st.proxies.length);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    // Прокси, добавленный на этом шаге: повторная попытка исправляет его, а не создаёт второй.
    const mine = useRef<string | null>(null);
    useEffect(() => setError(null), [draft.raw]);

    /** Добавляет прокси из черновика или исправляет добавленный раньше и делает его активным. */
    const saveDraft = async () => {
        const old = new Set(st.proxies.map((p) => p.id));
        const known = mine.current && old.has(mine.current) ? mine.current : null;
        const r = known ? await api.updateProxy(known, draft.raw, "") : await api.addProxy(draft.raw, "");
        const id = known ?? r.state.proxies.find((p) => !old.has(p.id))?.id;
        mine.current = id ?? null;
        publish(r.state);
        if (id && r.state.active !== id) publish((await api.setActive(id)).state);
        return id;
    };

    const submit = async () => {
        if (busy || (adding && !draft.ok)) return;
        setBusy(true);
        setError(null);
        try {
            const id = adding ? await saveDraft() : st.proxies.find((p) => p.active)?.id;
            if (id) await api.ping(id);
            next();
        } catch (e) { setError(errText(e)); }
        setBusy(false);
    };
    const pick = (id: string) => {
        setError(null);
        run(api.setActive(id));
    };
    const switchMode = () => {
        setError(null);
        setAdding(!adding);
    };

    return (
        <Screen title={adding ? "Вставьте данные прокси" : "Через какой прокси идти"} onSubmit={submit}
            text={adding
                ? "Скопируйте их из письма или личного кабинета сервиса, где вы взяли прокси. Можно вставить строку целиком."
                : "Выберите один из сохранённых или добавьте новый."}
            actions={<>
                {error && <Button variant="ghost" onClick={next}>Продолжить без проверки</Button>}
                <Button type="submit" variant="primary" busy={busy} disabled={adding && !draft.ok}>{error ? "Проверить ещё раз" : "Проверить и продолжить"}</Button>
            </>}>
            {adding ? <Panel pad><ProxyFields draft={draft} autoFocus /></Panel> : <SavedProxies proxies={st.proxies} onPick={pick} />}
            {st.proxies.length > 0 && !mine.current && (
                <button type="button" className="link" onClick={switchMode}>{adding ? "Выбрать из сохранённых" : "Добавить другой прокси"}</button>
            )}
            {busy && <p className="hint" role="status">Проверяю связь с прокси…</p>}
            {error && <div className="callout" role="alert"><Ico d={I.alert} /><span><b>Прокси не отвечает.</b> {reason(error)} Проверьте адрес, логин и пароль.</span></div>}
        </Screen>
    );
}

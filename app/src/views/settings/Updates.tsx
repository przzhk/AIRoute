import { useState } from "react";
import { Button } from "../../components/Button";
import { api } from "../../ipc/api";
import type { State } from "../../ipc/types";
import { errText } from "../../lib/format";
import { noteLines, updateStep, type UpdateStep } from "../../lib/updatePanel";
import { fmtWhen } from "../../lib/when";
import { noteFound, startUpdate, useUpdate } from "../../store/update";

const SHOWN = 5;

function Notes({ lines }: { lines: string[] }) {
    const [all, setAll] = useState(false);
    if (!lines.length) return null;
    return (
        <>
            <ul className="upd-notes">{(all ? lines : lines.slice(0, SHOWN)).map((line, i) => <li key={i}>{line}</li>)}</ul>
            {lines.length > SHOWN && <button type="button" className="link" aria-expanded={all} onClick={() => setAll(!all)}>{all ? "Свернуть" : "Показать всё"}</button>}
        </>
    );
}

/** Линия между станциями: по ней идёт капсула, она заполняется загрузкой или рвётся при неудаче. */
function Track({ step, percent }: { step: UpdateStep; percent: number | null }) {
    const loading = step === "downloading" || step === "installing";
    const full = step === "installing" ? 100 : percent ?? 0;
    const run = step === "checking" || (step === "downloading" && percent === null);
    return (
        <div className="upd-track" data-broken={step === "failed" || step === "uncheckable" || undefined}
            {...(loading ? { role: "progressbar", "aria-label": "Загрузка обновления", "aria-valuemin": 0, "aria-valuemax": 100, "aria-valuenow": percent ?? undefined } : { "aria-hidden": true })}>
            <i className="fill" style={{ transform: `scaleX(${loading ? full / 100 : 0})` }} />
            {run && <span className="run"><i /></span>}
        </div>
    );
}

/** Крупная строка под линией и пояснение к ней. */
function words(step: UpdateStep, percent: number | null, when: string, reason: string, offline: boolean): [string, string] {
    switch (step) {
        case "never": return ["Ещё не проверяли", "Нажмите «Проверить», чтобы узнать, есть ли новая версия."];
        case "latest": return ["Последняя версия", `Проверено ${when}.`];
        case "checking": return ["Проверяю…", "Смотрю, есть ли новая версия."];
        case "uncheckable": return offline
            ? ["Нет сети", "Проверить обновления сейчас нельзя. Повторите, когда сеть вернётся."]
            : ["Не получилось проверить", reason];
        case "available": return ["Есть новая версия", offline ? "Сейчас нет сети: обновить получится, когда она вернётся." : ""];
        case "downloading": return [percent === null ? "Скачиваю…" : `Скачиваю: ${Math.round(percent)} %`, "Пока идёт загрузка, AIRoute работает как обычно."];
        case "installing": return ["Устанавливаю", "AIRoute перезапустится сам."];
        case "failed": return ["Не получилось обновить", reason];
    }
}

export function Updates({ st }: { st: State }) {
    // программа могла найти версию сама, ещё до открытия этой страницы
    const { found, percent, installing, error } = useUpdate();
    const [checking, setChecking] = useState(false);
    const [checkError, setCheckError] = useState<string | null>(null);
    const offline = st.link.phase === "offline";
    const step = updateStep({ found: !!found, installing, percent, error, checking, checkError, offline, checked: !!st.lastUpdateCheck });

    const check = async () => {
        setChecking(true);
        setCheckError(null);
        try {
            const r = await api.checkUpdate();
            noteFound(r.available && r.version ? { version: r.version, notes: r.notes ?? null } : null);
        } catch (e) { setCheckError(errText(e)); }
        setChecking(false);
    };

    const when = st.lastUpdateCheck ? fmtWhen(st.lastUpdateCheck, Date.now()) : "";
    const [title, text] = words(step, percent, when, (found ? error : checkError) ?? "", offline);
    const look = step === "failed" ? "warn" : found ? "new" : "plain";

    return (
        <section className="panel upd" data-look={look} data-step={step} aria-label="Обновления">
            <div className="upd-map">
                <span className="node have" aria-hidden />
                <Track step={step} percent={percent} />
                {found
                    ? <span className="node next" aria-hidden data-on={step === "installing" || undefined} />
                    : <Button disabled={step === "checking"} onClick={check}>{step === "uncheckable" ? "Повторить" : "Проверить"}</Button>}
            </div>
            {found && (
                <div className="upd-versions">
                    <span><b>{st.version}</b><small>установлена</small></span>
                    <span aria-hidden>→</span>
                    <span><b>{found.version}</b><small>новая</small></span>
                </div>
            )}
            <div className="upd-say">
                {!found && <b className="upd-now" aria-label={`Установлена версия ${st.version}`}>{st.version}</b>}
                <div role="status">
                    <h3>{title}</h3>
                    {text && <p>{text}</p>}
                </div>
            </div>
            {found && (
                <>
                    {step === "available" && <Notes lines={noteLines(found.notes)} />}
                    {(step === "available" || step === "failed") && (
                        <Button className="upd-go" disabled={offline} onClick={startUpdate}>{step === "failed" ? "Повторить" : "Обновить"}</Button>
                    )}
                </>
            )}
            <p className="source">Новые версии берутся с GitHub и устанавливаются, только если подписаны автором.</p>
        </section>
    );
}

// Защита от утечки: включена ли, кто заморожен, что недавно происходило и что можно сделать прямо сейчас.
import { useState } from "react";
import { Button } from "../../components/Button";
import { Sheet } from "../../components/Sheet";
import { api } from "../../ipc/api";
import type { State } from "../../ipc/types";
import { listText } from "../../lib/format";
import { run, setOption, toastError } from "../../lib/run";
import { useLinkEvents } from "../../store/linkEvents";
import { EventList } from "./EventList";

/** Одна фраза о том, что защита делает в эту минуту. */
function now(st: State) {
    const { guard, link } = st;
    if (!guard.protect) return "Если прокси перестанет отвечать, программы смогут выйти в сеть напрямую.";
    if (guard.frozen.length) return `Заморожены: ${listText(guard.frozen.map((f) => f.name))}. Разморозка запустит их, но сервисы ИИ останутся закрытыми.`;
    if (link.phase === "off") return "Начнёт действовать, когда вы включите AIRoute.";
    if (guard.released) return "Программы разморожены вами. Сервисы ИИ остаются закрытыми.";
    return guard.freeze
        ? "Пропадёт прокси — программы замрут и не выйдут в сеть с вашего адреса."
        : "Пропадёт прокси — сервисы ИИ закроются. Замораживание программ выключено.";
}

export function GuardPanel({ st }: { st: State }) {
    const events = useLinkEvents();
    const [all, setAll] = useState(false);
    const [trying, setTrying] = useState(false);
    const { guard, link } = st;
    const broken = link.phase === "reconnecting" || link.phase === "offline" || link.phase === "blocked";

    const retry = async () => {
        setTrying(true);
        try { await api.retryLink(); } catch (e) { toastError(e); }
        setTrying(false);
    };

    return (
        <section className="panel guard">
            <header>
                <h2>Защита от утечки</h2>
                <span className={`st ${guard.protect ? "st-on" : "st-warn"}`}>{guard.protect ? "включена" : "выключена"}</span>
                <span className="grow" />
                {events.length > 0 && <button type="button" className="link" onClick={() => setAll(true)}>Журнал</button>}
            </header>
            <p className="guard-now">
                {now(st)}
            </p>

            {(broken || !guard.protect) && (
                <div className="btns">
                    {broken && <Button size="s" busy={trying} onClick={retry}>Проверить сейчас</Button>}
                    {guard.frozen.length > 0 && <Button size="s" onClick={() => run(api.releaseFrozen())}>Разморозить</Button>}
                    {!guard.protect && <Button size="s" variant="primary" onClick={() => setOption("protect", true)}>Включить защиту</Button>}
                </div>
            )}

            {events.length
                ? <EventList events={events.slice(0, 3)} />
                : <p className="guard-empty">С запуска обрывов связи не было.</p>}

            <Sheet open={all} onClose={() => setAll(false)} title="События связи">
                <div className="events-scroll"><EventList events={events} /></div>
                <div className="btns end"><Button onClick={() => setAll(false)}>Закрыть</Button></div>
            </Sheet>
        </section>
    );
}

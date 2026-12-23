import { useEffect } from "react";
import { Button } from "../components/Button";
import { Panel } from "../components/Panel";
import { AutostartRow } from "../components/PrefRows";
import { api } from "../ipc/api";
import type { State } from "../ipc/types";
import { countryName, listText } from "../lib/format";
import { isRouted, ROUTE } from "../lib/routing";
import { run } from "../lib/run";
import { useChecks } from "../store/useChecks";
import { RestartList, useRestarts } from "./RestartList";
import { Screen } from "./Screen";
import { SetupChecks } from "./SetupChecks";
import { SetupScheme } from "./SetupScheme";
import { ToolOffers } from "./ToolOffers";

type Look = "off" | "wait" | "on" | "warn" | "stop";

/** Цвет поля и слова на нём: по фазе связи, а пока идёт проверка сайтов — по ней. */
function words(st: State, checking: boolean, broken: boolean, who: string): [Look, string, string] {
    if (!st.on) return ["off", "Осталось включить", "Нажмите на переключатель. Выключить можно в любой момент, прежние настройки Windows вернутся."];
    const phase = st.link.phase;
    if (phase === "blocked") return ["stop", `Стоп: ${countryName(st.country) || "страна"}`, "Прокси вышел в стране, где сервисы ИИ закрыты. Поменяйте прокси."];
    if (phase === "reconnecting" || phase === "offline") {
        const why = phase === "offline" ? "На компьютере нет сети." : "Прокси не отвечает.";
        return ["warn", "Нет связи", st.guard.protect ? `${why} Выбранное не выйдет в сеть напрямую, пока связь не вернётся.` : `${why} AIRoute пробует снова.`];
    }
    if (phase !== "online") return ["wait", "Подключаемся", "Проверяем прокси и страну выхода."];
    if (checking) return ["on", "Проверяю сайты", "Обычно это занимает до 20 секунд."];
    if (broken) return ["warn", "Есть проблема", "Прокси включён, но проверка не прошла. Подробности ниже."];
    return ["on", "Всё работает", `Через прокси: ${who}.`];
}

export function PowerStep({ st, back, fix, done }: { st: State; back: () => void; fix: () => void; done: () => void }) {
    const { items: checks, checking, check, clear } = useChecks();
    const restarts = useRestarts();
    const chosen = st.apps.filter((a) => isRouted(st, ROUTE[a.id]));
    const reopen = chosen.filter((a) => a.running);
    const broken = !!checks?.some((c) => (c.id === "conn" || c.id === "country") && c.status === "fail");

    const recheck = () => {
        clear();
        check();
    };
    const toggle = async () => {
        const r = await run(api.set("togglePower", null));
        if (r?.state.on) recheck();
        else clear();
    };
    useEffect(() => { if (st.on) recheck(); }, []);

    const who = chosen.length ? listText(chosen.map((a) => a.name)) : "выбранные сервисы";
    const [look, title, text] = words(st, checking, broken, who);
    const bad = broken || look === "stop" || look === "warn";

    return (
        <Screen onSubmit={done} back={back}
            hero={(
                <section className="connect" data-look={look}>
                    <h1 tabIndex={-1}>{title}</h1>
                    <p className="lead" role="status">{text}</p>
                    <SetupScheme st={st} onToggle={toggle} />
                </section>
            )}
            actions={<>
                {st.on && bad && <Button onClick={fix}>Изменить прокси</Button>}
                <Button type="submit" variant={st.on ? "primary" : "default"}>{st.on ? "Открыть AIRoute" : "Закончить без включения"}</Button>
            </>}>
            {st.on && checks && <SetupChecks checks={checks} />}
            {st.on && checks && !broken && reopen.length > 0 && <RestartList apps={reopen} {...restarts} />}
            {st.on && <ToolOffers st={st} apps={chosen} later="Установить можно позже в разделе «Программы»." />}
            <Panel className="boot-row"><AutostartRow on={st.autostart} /></Panel>
        </Screen>
    );
}

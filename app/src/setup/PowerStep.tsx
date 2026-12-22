import { useEffect } from "react";
import { api } from "../ipc/api";
import type { State } from "../ipc/types";
import { listText } from "../lib/format";
import { isRouted, ROUTE } from "../lib/routing";
import { run } from "../lib/run";
import { PowerSwitch } from "../power/PowerSwitch";
import { useChecks } from "../store/useChecks";
import { RestartList, useRestarts } from "./RestartList";
import { Screen } from "./Screen";
import { SetupChecks } from "./SetupChecks";

export function PowerStep({ st, back, fix, done }: { st: State; back: () => void; fix: () => void; done: () => void }) {
    const { items: checks, checking, check, clear } = useChecks();
    const restarts = useRestarts();
    const chosen = st.apps.filter((a) => isRouted(st, ROUTE[a.id]));
    const reopen = chosen.filter((a) => a.running);
    const broken = checks?.some((c) => (c.id === "conn" || c.id === "country") && c.status === "fail");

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

    const title = !st.on ? "Осталось включить" : checking ? "Проверяю, что всё открывается" : broken ? "Прокси включён, но есть проблема" : "Готово, AIRoute работает";
    const who = chosen.length ? listText(chosen.map((a) => a.name)) : "Выбранные сервисы";
    return (
        <Screen title={title} onSubmit={done} back={back}
            text={!st.on ? "Нажмите на переключатель. Выключить прокси можно в любой момент, прежние настройки Windows вернутся." : `Через прокси: ${who}.`}
            actions={<>
                {broken && <button type="button" className="btn" onClick={fix}>Изменить прокси</button>}
                <button className={`btn ${st.on ? "primary" : ""}`}>{st.on ? "Открыть AIRoute" : "Закончить без включения"}</button>
            </>}>
            <div className="setup-power"><PowerSwitch on={st.on} onToggle={toggle} height={80} /></div>
            {st.on && checking && <p className="hint wait" role="status"><span className="spin" />Обычно это занимает до 20 секунд</p>}
            {st.on && checks && <SetupChecks checks={checks} />}
            {st.on && checks && !broken && reopen.length > 0 && <RestartList apps={reopen} {...restarts} />}
        </Screen>
    );
}

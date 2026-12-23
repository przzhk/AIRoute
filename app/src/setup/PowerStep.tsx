import { useEffect } from "react";
import { Button } from "../components/Button";
import { Panel } from "../components/Panel";
import { AutostartRow } from "../components/PrefRows";
import { Field } from "../components/scheme/Field";
import { usePower } from "../components/scheme/usePower";
import type { State } from "../ipc/types";
import { isRouted, ROUTE } from "../lib/routing";
import { useChecks } from "../store/useChecks";
import { RestartList, useRestarts } from "./RestartList";
import { Screen } from "./Screen";
import { SetupChecks } from "./SetupChecks";
import { ToolOffers } from "./ToolOffers";

/** Подсказка под схемой: что сделать дальше. Что происходит, говорит само поле. */
function hint(st: State, checking: boolean) {
    if (!st.on) return "Нажмите на переключатель. Выключить можно в любой момент, прежние настройки Windows вернутся.";
    if (checking) return "Проверяю, открываются ли сайты. Обычно это занимает до 20 секунд.";
    return "";
}

type Props = { st: State; back: () => void; fix: () => void; choose: () => void; done: () => void };

export function PowerStep({ st, back, fix, choose, done }: Props) {
    const { items: checks, checking, check, clear } = useChecks();
    const restarts = useRestarts();
    const power = usePower(st);
    const chosen = st.apps.filter((a) => isRouted(st, ROUTE[a.id]));
    const reopen = chosen.filter((a) => a.running);
    const broken = !!checks?.some((c) => (c.id === "conn" || c.id === "country") && c.status === "fail");
    const phase = st.link.phase;
    const bad = broken || phase === "blocked" || phase === "reconnecting" || phase === "offline";

    // включили здесь, из трея или сочетанием клавиш: проверка идёт заново, а после выключения убирается
    useEffect(() => {
        clear();
        if (st.on) check();
    }, [st.on]);

    const next = hint(st, checking);

    return (
        <Screen onSubmit={done} back={back}
            hero={(
                <div className="setup-field" data-focus tabIndex={-1} aria-label="Включение">
                    <Field st={st} onToggle={power.toggle} onStation={choose} onProxy={fix} />
                </div>
            )}
            actions={<>
                {st.on && bad && <Button onClick={fix}>Изменить прокси</Button>}
                <Button type="submit" variant={st.on ? "primary" : "default"}>{st.on ? "Открыть AIRoute" : "Закончить без включения"}</Button>
            </>}>
            {next && <p className="hint">{next}</p>}
            {/* при обрыве и стопе прежний итог проверки уже неверен: что случилось, говорит поле */}
            {phase === "online" && checks && <SetupChecks checks={checks} />}
            {phase === "online" && checks && !broken && reopen.length > 0 && <RestartList apps={reopen} {...restarts} />}
            {st.on && <ToolOffers st={st} apps={chosen} later="Установить можно позже в разделе «Программы»." />}
            <Panel className="boot-row"><AutostartRow on={st.autostart} /></Panel>
            {power.sheet}
        </Screen>
    );
}

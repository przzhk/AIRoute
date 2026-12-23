import { useState } from "react";
import { Button } from "../../components/Button";
import { CheckList } from "../../components/CheckList";
import { Field } from "../../components/scheme/Field";
import { usePower } from "../../components/scheme/usePower";
import { Sheet } from "../../components/Sheet";
import type { State } from "../../ipc/types";
import { wantApp } from "../../lib/wantedApp";
import { useChecks } from "../../store/useChecks";
import type { Tab } from "../../windows/sections";
import { ConnPanel } from "./ConnPanel";
import { GuardPanel } from "./GuardPanel";
import { useSpeed } from "./useSpeed";

/** Пока прокси нет, вместо схемы приглашение его добавить. */
function Start({ openSetup, addByHand }: { openSetup: () => void; addByHand: () => void }) {
    return (
        <main className="page start">
            <h1>Добавьте прокси, чтобы начать</h1>
            <p>AIRoute пустит через него Claude, ChatGPT и другие ИИ-программы. Остальные сайты и программы будут работать как раньше.</p>
            <div className="btns">
                <Button variant="primary" size="l" onClick={openSetup}>Начать настройку</Button>
                <Button size="l" onClick={addByHand}>Добавить вручную</Button>
            </div>
        </main>
    );
}

type Props = { st: State; go: (tab: Tab) => void; openSetup: () => void };

function Dashboard({ st, go }: Omit<Props, "openSetup">) {
    const { items: checks, checking, check } = useChecks();
    const [checkedAt, setCheckedAt] = useState<number | null>(null);
    const [sheet, setSheet] = useState(false);
    const speed = useSpeed();
    const power = usePower(st);
    const active = st.proxies.find((p) => p.active)!;

    const runCheck = async () => {
        const items = await check();
        if (!items) return;
        setCheckedAt(Date.now());
        if (items.some((i) => i.status === "fail")) setSheet(true);
    };

    return (
        <main className="page home">
            <Field st={st} onToggle={power.toggle} onProxy={() => go("proxies")}
                onStation={(id) => { wantApp(id); go("apps"); }} />
            <div className="low">
                <ConnPanel st={st} active={active} speed={speed}
                    checks={checks} checking={checking} checkedAt={checkedAt} onCheck={runCheck} onDetails={() => setSheet(true)} />
                <GuardPanel st={st} />
            </div>

            {power.sheet}
            <Sheet open={sheet} onClose={() => setSheet(false)} title="Проверка прокси">
                {checks && <CheckList items={checks} />}
                <div className="btns end"><Button onClick={() => setSheet(false)}>Закрыть</Button></div>
            </Sheet>
        </main>
    );
}

export default function Home({ st, go, openSetup }: Props) {
    if (!st.proxies.some((p) => p.active)) return <Start openSetup={openSetup} addByHand={() => go("proxies")} />;
    return <Dashboard st={st} go={go} />;
}

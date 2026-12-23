import { useState } from "react";
import { CheckList } from "../../components/CheckList";
import { Sheet } from "../../components/Sheet";
import type { State } from "../../ipc/types";
import { isRouted, otherServices } from "../../lib/routing";
import { useChecks } from "../../store/useChecks";
import type { Tab } from "../../windows/Titlebar";
import { AppListPanel } from "./AppListPanel";
import { ConnPanel } from "./ConnPanel";
import { StatusPanel } from "./StatusPanel";
import { useSpeed } from "./useSpeed";

/** Пока прокси нет, вместо панелей приглашение его добавить. */
function Start({ openSetup, addByHand }: { openSetup: () => void; addByHand: () => void }) {
    return (
        <main className="page start">
            <h1>Добавьте прокси, чтобы начать</h1>
            <p>AIRoute пустит через него Claude, ChatGPT и другие ИИ-программы. Остальные сайты и программы будут работать как раньше.</p>
            <div className="btns">
                <button className="btn primary big" onClick={openSetup}>Начать настройку</button>
                <button className="btn big" onClick={addByHand}>Добавить вручную</button>
            </div>
        </main>
    );
}

export default function Home({ st, go, openSetup }: { st: State; go: (tab: Tab) => void; openSetup: () => void }) {
    const { items: checks, checking, check } = useChecks();
    const [checkedAt, setCheckedAt] = useState<number | null>(null);
    const [sheet, setSheet] = useState(false);
    const speed = useSpeed();

    const runCheck = async () => {
        const items = await check();
        if (!items) return;
        setCheckedAt(Date.now());
        if (items.some((i) => i.status === "fail")) setSheet(true);
    };

    const active = st.proxies.find((p) => p.active);
    if (!active) return <Start openSetup={openSetup} addByHand={() => go("proxies")} />;
    const services = otherServices(st).filter((s) => isRouted(st, s.key)).length;

    return (
        <main className="page home">
            <StatusPanel st={st} services={services} />
            <ConnPanel st={st} active={active} speed={speed}
                checks={checks} checking={checking} checkedAt={checkedAt} onCheck={runCheck} onDetails={() => setSheet(true)} />
            <AppListPanel st={st} services={services} configure={() => go("apps")} />

            <Sheet open={sheet} onClose={() => setSheet(false)} title="Проверка прокси">
                {checks && <CheckList items={checks} />}
                <div className="btns end"><button className="btn" onClick={() => setSheet(false)}>Закрыть</button></div>
            </Sheet>
        </main>
    );
}

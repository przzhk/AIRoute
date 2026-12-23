import { Uptime } from "../../components/Uptime";
import { api } from "../../ipc/api";
import type { State } from "../../ipc/types";
import { listText } from "../../lib/format";
import { isInstalled, isRouted, ROUTE } from "../../lib/routing";
import { run } from "../../lib/run";
import { PowerPill } from "../../components/PowerPill";
import { useInstalled } from "../../store/native";

/** Фраза под «Включено»: что именно сейчас идёт через прокси. */
function summary(st: State, routed: string[], chosen: boolean) {
    if (!st.on) return "Программы идут напрямую, без прокси.";
    if (routed.length) return `${listText(routed)} ${routed.length > 1 ? "идут" : "идёт"} через прокси. Всё, что вы не выбрали, работает напрямую.`;
    return chosen ? "Через прокси идут только выбранные сервисы." : "Прокси включён, но ни одна программа не выбрана.";
}

export function StatusPanel({ st, services }: { st: State; services: number }) {
    const installed = useInstalled();
    const routed = st.apps.filter((a) => isRouted(st, ROUTE[a.id]) && isInstalled(a, installed)).map((a) => a.name);
    // выбранная программа может быть не установлена, но её сайты в браузере всё равно идут через прокси
    const chosen = services > 0 || st.apps.some((a) => isRouted(st, ROUTE[a.id]));
    return (
        <section className="panel status">
            <div>
                <h1>{st.on ? "Включено" : "Выключено"}</h1>
                <p>{summary(st, routed, chosen)}</p>
                {st.on && !!st.onSince && <Uptime since={st.onSince} />}
            </div>
            <PowerPill on={st.on} size="l" onToggle={() => run(api.set("togglePower", null))} />
        </section>
    );
}

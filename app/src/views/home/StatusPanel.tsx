import { Uptime } from "../../components/Uptime";
import { api } from "../../ipc/api";
import type { State } from "../../ipc/types";
import { listText } from "../../lib/format";
import { isInstalled, isRouted, ROUTE } from "../../lib/routing";
import { run } from "../../lib/run";
import { PowerSwitch } from "../../power/PowerSwitch";
import { useInstalled } from "../../store/native";

/** Фраза под «Включено»: что именно сейчас идёт через прокси. */
function summary(st: State, routed: string[], services: number) {
    if (!st.on) return "Программы идут напрямую, без прокси.";
    if (routed.length) return `${listText(routed)} ${routed.length > 1 ? "идут" : "идёт"} через прокси. Всё, что вы не выбрали, работает напрямую.`;
    return services ? "Через прокси идут только выбранные сервисы." : "Прокси включён, но ни одна программа не выбрана.";
}

export function StatusPanel({ st, services }: { st: State; services: number }) {
    const installed = useInstalled();
    const routed = st.apps.filter((a) => isRouted(st, ROUTE[a.id]) && isInstalled(a, installed)).map((a) => a.name);
    return (
        <section className="panel status">
            <div>
                <h1>{st.on ? "Включено" : "Выключено"}</h1>
                <p>{summary(st, routed, services)}</p>
                {st.on && !!st.onSince && <Uptime since={st.onSince} />}
            </div>
            <PowerSwitch on={st.on} onToggle={() => run(api.set("togglePower", null))} />
        </section>
    );
}

import { AppIcon } from "../../components/AppIcon";
import type { State } from "../../ipc/types";
import { appStatus } from "../../lib/routing";
import { useAppIcons, useInstalled } from "../../store/native";

export function AppListPanel({ st, services, configure }: { st: State; services: number; configure: () => void }) {
    const icons = useAppIcons();
    const installed = useInstalled();
    return (
        <section className="panel applist">
            <header><h2 className="grow">Программы</h2><button className="btn" onClick={configure}>Настроить</button></header>
            <ul>
                {st.apps.map((a) => {
                    const [cls, label] = appStatus(a, installed);
                    return (
                        <li key={a.id} className={cls === "st-idle" ? "idle" : ""}>
                            <AppIcon id={a.id} icon={icons[a.id]} size={36} /><span className="nm">{a.name}</span><span className={`st ${cls}`}>{label}</span>
                        </li>
                    );
                })}
                {services > 0 && (
                    <li><AppIcon id="other" size={36} /><span className="nm">Ещё сервисы</span><span className={`st ${st.on ? "st-on" : "st-idle"}`}>выбрано: {services}</span></li>
                )}
            </ul>
        </section>
    );
}

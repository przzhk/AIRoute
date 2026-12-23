// Временная замена схемы на последнем шаге: та же линия, что на главной, без веток. Когда будет готова
// общая схема (components/scheme), этот файл заменяется ей; снаружи нужны только st и onToggle.
import { AppIcon } from "../components/AppIcon";
import { Flag } from "../components/Flag";
import { I, Ico } from "../components/Ico";
import { PowerPill } from "../components/PowerPill";
import type { State } from "../ipc/types";
import { countryName } from "../lib/format";
import { isRouted, ROUTE } from "../lib/routing";
import { useAppIcons } from "../store/native";

export function SetupScheme({ st, onToggle }: { st: State; onToggle: () => void }) {
    const icons = useAppIcons();
    const apps = st.apps.filter((a) => isRouted(st, ROUTE[a.id]));
    return (
        <div className="line-map">
            <div className="stop pc"><span className="node"><Ico d={I.computer} /></span><span>Компьютер</span></div>
            <i className="track a" />
            <div className="stop power"><PowerPill on={st.on} onToggle={onToggle} /><span>{st.on ? "AIRoute включён" : "AIRoute выключен"}</span></div>
            <i className="track b" />
            <div className="stop exit"><span className="node"><Flag code={st.on ? st.country : ""} size={34} /></span><span>{st.on && st.country ? countryName(st.country) : "Прокси"}</span></div>
            <i className="track c" />
            <ul className="stop ends" aria-label="Выбранные программы">
                {apps.map((a) => <li key={a.id} title={a.name}><AppIcon id={a.id} icon={icons[a.id]} size={30} /></li>)}
            </ul>
        </div>
    );
}

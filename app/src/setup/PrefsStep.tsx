import { AutostartRow, NotifyRow, ThemeRow } from "../components/PrefRows";
import type { State } from "../ipc/types";
import { Screen } from "./Screen";

export function PrefsStep({ st, next, back }: { st: State; next: () => void; back: () => void }) {
    return (
        <Screen title="Как AIRoute будет работать" text="Всё это можно поменять позже в настройках." onSubmit={next} back={back} actions={<button className="btn primary">Продолжить</button>}>
            <div className="panel rows">
                <AutostartRow on={st.autostart} />
                <NotifyRow on={st.notify} />
                <ThemeRow theme={st.theme} />
            </div>
        </Screen>
    );
}

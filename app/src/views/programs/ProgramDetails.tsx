import { useState } from "react";
import { Button } from "../../components/Button";
import { Switch } from "../../components/Switch";
import { api } from "../../ipc/api";
import type { AppView, State } from "../../ipc/types";
import { announce, setOption } from "../../lib/run";
import { refreshApps } from "../../store/native";
import { Block } from "./Block";

/** Сама программа для Windows: открыта ли, запустить или перезапустить. */
export function Desktop({ app, here }: { app: AppView; here: boolean }) {
    const [busy, setBusy] = useState(false);
    const start = async () => {
        setBusy(true);
        // программа появляется в списке процессов не сразу
        if (await announce(app.running ? api.restartApp(app.id) : api.launchApp(app.id))) setTimeout(refreshApps, 5000);
        setBusy(false);
    };
    const text = !here ? "Не установлен на этом компьютере. Переключатель можно включить заранее."
        // когда программу открыли, интерфейс не знает, поэтому совет один для всех открытых
        : app.running ? "Открыт. После смены переключателя нужен перезапуск."
        : "Не запущен.";
    return (
        <Block title="Программа для Windows" action={here && <Button size="s" busy={busy} onClick={start}>{app.running ? "Перезапустить" : "Запустить"}</Button>}>
            <p>
                {text}
                {app.id === "chatgpt" && " Codex находится внутри этой программы."}
                {app.id === "cursor" && " Раньше назывался Cursor."}
            </p>
        </Block>
    );
}

/** Редактор Antigravity IDE читает прокси только из своих настроек. */
export function AntigravityIde({ st }: { st: State }) {
    const found = st.antigravityInstalled || st.antigravity;
    return (
        <Block title="Настройки Antigravity IDE" action={<Switch label="Настройки Antigravity IDE" on={st.antigravity} disabled={!found} onChange={(v) => setOption("antigravity", v)} />}>
            <p>{found ? <>Для редактора: прокси запишется в <code>http.proxy</code>, он нужен для входа и агента.</> : "Редактор Antigravity IDE не найден на этом компьютере."}</p>
        </Block>
    );
}

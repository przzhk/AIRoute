import { useState } from "react";
import { AppIcon } from "../components/AppIcon";
import { I, Ico } from "../components/Ico";
import { Row } from "../components/Row";
import { api } from "../ipc/api";
import type { AppView } from "../ipc/types";
import { announce } from "../lib/run";
import { useAppIcons } from "../store/native";

type Restarts = Record<string, "busy" | "done">;

/** Перезапуски, нажатые на последнем шаге. Живут в шаге, а не в списке: список пропадает при выключении. */
export function useRestarts() {
    const [restarted, setRestarted] = useState<Restarts>({});
    const restart = async (id: string) => {
        setRestarted((x) => ({ ...x, [id]: "busy" }));
        if (await announce(api.restartApp(id))) setRestarted((x) => ({ ...x, [id]: "done" }));
        else setRestarted(({ [id]: _, ...x }) => x);
    };
    return { restarted, restart };
}

export function RestartList({ apps, restarted, restart }: { apps: AppView[] } & ReturnType<typeof useRestarts>) {
    const icons = useAppIcons();
    return (
        <>
            <h2 className="sec">Перезапустите открытые программы</h2>
            <p className="hint under">Они пойдут через прокси только после перезапуска. Сначала сохраните в них работу.</p>
            <div className="panel rows">
                {apps.map((a) => {
                    const state = restarted[a.id];
                    return (
                        <Row key={a.id} lead={<AppIcon id={a.id} icon={icons[a.id]} size={32} />} title={a.name} desc={state === "done" && "Перезапущена"}>
                            {state === "done"
                                ? <Ico d={I.check} className="good" />
                                : (
                                    <button type="button" className="btn" disabled={state === "busy"} onClick={() => restart(a.id)}>
                                        {state === "busy" && <span className="spin" />}Перезапустить
                                    </button>
                                )}
                        </Row>
                    );
                })}
            </div>
        </>
    );
}

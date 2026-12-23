import { useState } from "react";
import { AppIcon } from "../components/AppIcon";
import { Button } from "../components/Button";
import { Panel } from "../components/Panel";
import { api } from "../ipc/api";
import type { RouteOption, State } from "../ipc/types";
import { isInstalled, isRouted, otherServices, ROUTE } from "../lib/routing";
import { toastError } from "../lib/run";
import { publish } from "../store/appState";
import { useAppIcons, useInstalled } from "../store/native";
import { Screen } from "./Screen";
import { ToolOffers } from "./ToolOffers";

/** Отметки второго шага: что предлагает программа и что человек изменил. */
function useChoice(st: State, installed: Record<string, boolean>) {
    const [touched, setTouched] = useState<Record<string, boolean>>({});
    const known = Object.keys(installed).length > 0;
    // При первой настройке отмечаем то, что есть на компьютере. Дальше показываем сохранённый выбор.
    const suggest = !st.setupDone && known && st.apps.some((a) => isInstalled(a, installed));
    const options = [
        ...st.apps.map((a) => ({ key: ROUTE[a.id], on: suggest ? isInstalled(a, installed) : isRouted(st, ROUTE[a.id]) })),
        ...otherServices(st).map(({ key }) => ({ key, on: isRouted(st, key) })),
    ].map((o) => ({ ...o, on: touched[o.key] ?? o.on }));
    const on: Record<string, boolean> = Object.fromEntries(options.map((o) => [o.key, o.on]));
    const flip = (key: RouteOption) => setTouched((t) => ({ ...t, [key]: !on[key] }));
    return { known, options, on, flip, any: options.some((o) => o.on) };
}

export function AppsStep({ st, next, back }: { st: State; next: () => void; back: () => void }) {
    const icons = useAppIcons();
    const installed = useInstalled();
    const { known, options, on, flip, any } = useChoice(st, installed);
    const [busy, setBusy] = useState(false);

    const submit = async () => {
        if (busy || !any) return;
        setBusy(true);
        try {
            for (const o of options) if (o.on !== isRouted(st, o.key)) publish((await api.set(o.key, o.on)).state);
            next();
        } catch (e) { toastError(e); }
        setBusy(false);
    };

    return (
        <Screen title="Что пустить через прокси" text="Отмеченные программы и их сайты в браузере пойдут через прокси. Всё остальное не изменится." onSubmit={submit} back={back}
            actions={<>
                {!any && <span className="hint">Отметьте хотя бы одну программу</span>}
                <Button type="submit" variant="primary" busy={busy} disabled={!any}>Продолжить</Button>
            </>}>
            <Panel>
                {st.apps.map((a) => (
                    <label key={a.id} className="row pick">
                        <AppIcon id={a.id} icon={icons[a.id]} size={32} />
                        <span className="grow">
                            <span className="t">{a.name}</span>
                            {known && <span className="d">{isInstalled(a, installed) ? "Есть на этом компьютере" : "Не установлена. Можно отметить заранее"}</span>}
                        </span>
                        <input type="checkbox" checked={on[ROUTE[a.id]]} onChange={() => flip(ROUTE[a.id])} />
                    </label>
                ))}
            </Panel>
            <ToolOffers st={st} apps={st.apps.filter((a) => on[ROUTE[a.id]])} later="Установить можно на следующем шаге, когда заработает связь." />
            <h2 className="sec">Ещё сервисы</h2>
            <div className="chips">
                {otherServices(st).map((p) => (
                    <button type="button" key={p.key} className="pchip" aria-pressed={on[p.key]} title={p.domains.join(", ")} onClick={() => flip(p.key)}>
                        <AppIcon id={p.id} size={20} />{p.name}
                    </button>
                ))}
            </div>
        </Screen>
    );
}

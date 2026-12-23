import { useRef, useState } from "react";
import { Button } from "../components/Button";
import { I, Ico } from "../components/Ico";
import { Panel } from "../components/Panel";
import { Row } from "../components/Row";
import { Switch } from "../components/Switch";
import { api } from "../ipc/api";
import type { State } from "../ipc/types";
import { reducedMotion } from "../lib/motion";
import { setOption, toastError } from "../lib/run";
import { AddProxyForm } from "./AddProxyForm";
import { ProxyRow, type Ping } from "./ProxyRow";

export default function Proxies({ st }: { st: State }) {
    const [pings, setPings] = useState<Record<string, Ping>>({});
    const form = useRef<HTMLDivElement>(null);
    const setPing = (id: string, value: Ping) => setPings((p) => ({ ...p, [id]: value }));
    const ping = async (id: string) => {
        setPing(id, "…");
        try { setPing(id, await api.ping(id)); }
        catch (e) {
            setPing(id, null);
            toastError(e);
        }
    };
    const toForm = () => {
        form.current?.scrollIntoView({ block: "end", behavior: reducedMotion() ? "auto" : "smooth" });
        form.current?.querySelector("input")?.focus({ preventScroll: true });
    };
    const count = st.proxies.length;
    const text = !count ? "Добавьте первый: вставьте строку из письма или личного кабинета, где вы взяли прокси, или ссылку vless://."
        : count === 1 ? "Программы идут через этот прокси. Добавьте второй, чтобы было куда перейти, если он замолчит."
        : st.failover ? "Работает отмеченный. Если он перестанет отвечать, AIRoute попробует остальные по номерам."
        : "Работает только отмеченный: переход на запасные выключен.";
    // номера запасных идут по списку, без того, что работает сейчас
    const spares = st.proxies.filter((p) => !p.active);

    return (
        <main className="page">
            <header className="ph">
                <div><h1>Прокси</h1><p>{text}</p></div>
                {count > 0 && (
                    <div className="ph-btns">
                        {count > 4 && <Button icon={<Ico d={I.plus} />} onClick={toForm}>Добавить</Button>}
                        <Button icon={<Ico d={I.refresh} />} onClick={() => st.proxies.forEach((p) => ping(p.id))}>Проверить все</Button>
                    </div>
                )}
            </header>

            {count > 0 && (
                <Panel aria-label="Ваши прокси по порядку">
                    <ol className={st.failover ? "chain" : "chain solo"}>
                        {st.proxies.map((p, i) => (
                            <ProxyRow key={p.id} st={st} proxy={p} index={i} last={i === count - 1} spare={st.failover ? spares.indexOf(p) + 1 : 0}
                                ping={pings[p.id]} onPing={() => ping(p.id)} />
                        ))}
                    </ol>
                    <Row title="Переходить на запасной" desc="Если прокси не отвечает, AIRoute возьмёт следующий и пришлёт уведомление">
                        <Switch label="Переходить на запасной прокси" on={st.failover} onChange={(v) => setOption("failover", v)} />
                    </Row>
                </Panel>
            )}

            {count > 0 && <h2 className="sec">Добавить прокси</h2>}
            <div ref={form}><AddProxyForm autoFocus={!count} /></div>
        </main>
    );
}

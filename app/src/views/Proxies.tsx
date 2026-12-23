import { useState } from "react";
import { I, Ico } from "../components/Ico";
import { Row } from "../components/Row";
import { Switch } from "../components/Switch";
import { api } from "../ipc/api";
import type { State } from "../ipc/types";
import { setOption, toastError } from "../lib/run";
import { AddProxyForm } from "./AddProxyForm";
import { ProxyRow, type Ping } from "./ProxyRow";

export default function Proxies({ st }: { st: State }) {
    const [pings, setPings] = useState<Record<string, Ping>>({});
    const setPing = (id: string, value: Ping) => setPings((p) => ({ ...p, [id]: value }));
    const ping = async (id: string) => {
        setPing(id, "…");
        try { setPing(id, await api.ping(id)); }
        catch (e) {
            setPing(id, null);
            toastError(e);
        }
    };

    return (
        <main className="page">
            <header className="ph">
                <div><h1>Прокси</h1><p>{st.proxies.length ? "Программы идут через отмеченный прокси." : "Здесь появятся ваши прокси и серверы VLESS."}</p></div>
                {st.proxies.length > 0 && <button className="btn" onClick={() => st.proxies.forEach((p) => ping(p.id))}><Ico d={I.refresh} />Проверить все</button>}
            </header>

            {st.proxies.length > 0 && (
                <section className="panel rows">
                    {st.proxies.map((p, i) => (
                        <ProxyRow key={p.id} proxy={p} index={i} last={i === st.proxies.length - 1} failover={st.failover} ping={pings[p.id]} onPing={() => ping(p.id)} />
                    ))}
                    <Row title="Переходить на запасной" desc="Если прокси не отвечает, AIRoute возьмёт следующий по списку и пришлёт уведомление">
                        <Switch label="Переходить на запасной прокси" on={st.failover} onChange={(v) => setOption("failover", v)} />
                    </Row>
                </section>
            )}

            <h2 className="sec">Добавить прокси</h2>
            <AddProxyForm />
        </main>
    );
}

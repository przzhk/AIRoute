import { useState } from "react";
import { Button } from "../components/Button";
import { Panel } from "../components/Panel";
import { api } from "../ipc/api";
import type { ConnLog, Stats } from "../ipc/types";
import { fmtBytes } from "../lib/format";
import { quietly } from "../lib/quietly";
import type { Traffic } from "../lib/listTraffic";
import { SiteTable } from "./Sites";

function Journal({ log }: { log: ConnLog[] }) {
    return (
        <table className="sites journal">
            <thead><tr><th>Время</th><th>Сайт</th><th>Прокси</th><th className="n">Трафик</th><th className="n">Длилось</th></tr></thead>
            <tbody>
                {log.slice(0, 80).map((l, i) => (
                    <tr key={i}>
                        <td>{new Date(l.ts).toLocaleTimeString("ru-RU")}</td>
                        <td><span className="mono clip" title={l.host}>{l.host}</span></td>
                        <td><span className={l.error ? "bad clip" : "clip"} title={l.error ?? l.via}>{l.error ?? l.via}</span></td>
                        <td className="n">{fmtBytes(l.up + l.down)}</td>
                        <td className="n">{l.ms < 1000 ? `${l.ms} мс` : `${Math.round(l.ms / 1000)} с`}</td>
                    </tr>
                ))}
            </tbody>
        </table>
    );
}

/** Всё вместе с запуска программы. Сайты по спискам показаны в их строках, здесь только остальные. */
export function TrafficPanel({ stats, reload, rest }: { stats: Stats | null; reload: () => void; rest: Traffic }) {
    const [showLog, setShowLog] = useState(false);
    return (
        <>
            <div className="sec-row">
                <h2 className="sec">Трафик с запуска AIRoute</h2>
                <Button size="s" onClick={() => quietly(api.resetStats(), reload)}>Сбросить счётчики</Button>
            </div>
            <Panel pad>
                <dl className="totals">
                    <div><dt>Скачано</dt><dd>{fmtBytes(stats?.total_down ?? 0)}</dd></div>
                    <div><dt>Отправлено</dt><dd>{fmtBytes(stats?.total_up ?? 0)}</dd></div>
                    <div><dt>Соединений сейчас</dt><dd>{stats?.active ?? 0}</dd></div>
                </dl>
                {!stats?.hosts.length && <p className="hint">Здесь появятся сайты, которые прошли через прокси.</p>}
                {rest.hosts.length > 0 && (
                    <>
                        <h3 className="rest-title">Сайты вне списков</h3>
                        <SiteTable hosts={rest.hosts} />
                    </>
                )}
                <button type="button" className="link" aria-expanded={showLog} onClick={() => setShowLog(!showLog)}>
                    {showLog ? "Скрыть журнал соединений" : "Показать журнал соединений"}
                </button>
                {showLog && (stats?.log.length ? <Journal log={stats.log} /> : <p className="hint">Соединений пока не было.</p>)}
            </Panel>
        </>
    );
}

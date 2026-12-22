import { useState } from "react";
import { api } from "../ipc/api";
import type { ConnLog, HostStat } from "../ipc/types";
import { fmtBytes } from "../lib/format";
import { quietly } from "../lib/quietly";
import { useStats } from "../store/stats";

function Hosts({ hosts }: { hosts: HostStat[] }) {
    const max = Math.max(1, ...hosts.map((h) => h.up + h.down));
    return (
        <table className="tbl">
            <thead><tr><th>Сайт</th><th className="n">Трафик</th><th className="n">Соединений</th></tr></thead>
            <tbody>
                {hosts.slice(0, 9).map((h) => (
                    <tr key={h.host}>
                        <td>
                            <span className="mono clip">{h.host}</span>{h.errors > 0 && <span className="bad"> ошибок: {h.errors}</span>}
                            <span className="bar" style={{ transform: `scaleX(${Math.max(0.01, (h.up + h.down) / max)})` }} />
                        </td>
                        <td className="n">{fmtBytes(h.up + h.down)}</td><td className="n">{h.conns}</td>
                    </tr>
                ))}
            </tbody>
        </table>
    );
}

function Journal({ log }: { log: ConnLog[] }) {
    return (
        <table className="tbl log">
            <thead><tr><th>Время</th><th>Сайт</th><th>Прокси</th><th className="n">Трафик</th><th className="n">Длилось</th></tr></thead>
            <tbody>
                {log.slice(0, 80).map((l, i) => (
                    <tr key={i} className={l.error ? "bad" : ""}>
                        <td>{new Date(l.ts).toLocaleTimeString("ru-RU")}</td><td className="mono clip">{l.host}</td><td>{l.error ?? l.via}</td>
                        <td className="n">{fmtBytes(l.up + l.down)}</td><td className="n">{l.ms < 1000 ? `${l.ms} мс` : `${Math.round(l.ms / 1000)} с`}</td>
                    </tr>
                ))}
            </tbody>
        </table>
    );
}

export function TrafficPanel() {
    const { stats, reload } = useStats();
    const [showLog, setShowLog] = useState(false);
    const reset = () => quietly(api.resetStats(), reload);
    return (
        <>
            <div className="sec-row"><h2 className="sec">Трафик с запуска AIRoute</h2><button className="btn" onClick={reset}>Сбросить счётчики</button></div>
            <section className="panel pad">
                <dl className="reads">
                    <div><dt>Скачано</dt><dd><b>{fmtBytes(stats?.total_down ?? 0)}</b></dd></div>
                    <div><dt>Отправлено</dt><dd><b>{fmtBytes(stats?.total_up ?? 0)}</b></dd></div>
                    <div><dt>Соединений сейчас</dt><dd><b>{stats?.active ?? 0}</b></dd></div>
                </dl>
                {!stats?.hosts.length ? <p className="hint">Здесь появятся сайты, которые прошли через прокси.</p> : <Hosts hosts={stats.hosts} />}
                <button className="link" aria-expanded={showLog} onClick={() => setShowLog(!showLog)}>{showLog ? "Скрыть журнал соединений" : "Показать журнал соединений"}</button>
                {showLog && (stats?.log.length ? <Journal log={stats.log} /> : <p className="hint">Соединений пока не было.</p>)}
            </section>
        </>
    );
}

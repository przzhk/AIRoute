import { useEffect, useState } from "react";
import { api, fmtBytes, on, type Stats } from "../api";
import { AppIcon, Switch } from "../ui";
import { act, type ViewProps } from "./common";

export default function Sites({ st, setSt }: ViewProps) {
  const [extra, setExtra] = useState(st.extraDomains);
  const [stats, setStats] = useState<Stats | null>(null);
  const [log, setLog] = useState(false);
  useEffect(() => { api.stats().then(setStats).catch(() => {}); return on<Stats>("stats", setStats); }, []);
  const max = Math.max(1, ...(stats?.hosts.map((h) => h.up + h.down) ?? [1]));
  const set = (n: string, v: boolean) => { act(api.set(n, v), setSt).catch(() => {}); };

  return (
    <main className="page">
      <header className="ph">
        <div><h1>Адреса и трафик</h1><p>Через прокси идут адреса из списка и их поддомены. Сейчас в списке: {st.domains.length}.</p></div>
      </header>

      <section className="panel rows">
        {st.groups.map((g) => (
          <div className="row" key={g.id}><AppIcon id={g.id} size={32} /><div className="grow"><div className="t">{g.name}</div><div className="d">{g.hint}</div></div>
            <Switch label={g.name} on={!!st.groupsOn[g.id]} onChange={(v) => set(`group:${g.id}`, v)} /></div>
        ))}
      </section>

      <h2 className="sec">Ещё сервисы</h2>
      <div className="chips">
        {st.presets.map((p) => (
          <button key={p.id} className="pchip" aria-pressed={!!st.presetsOn[p.id]} title={p.domains.join(", ")} onClick={() => set(`preset:${p.id}`, !st.presetsOn[p.id])}><AppIcon id={p.id} size={20} />{p.name}</button>
        ))}
      </div>

      <h2 className="sec">Свои адреса</h2>
      <form className="panel pad" onSubmit={(e) => { e.preventDefault(); act(api.setExtra(extra), setSt).catch(() => {}); }}>
        <label className="field"><span>По одному на строку</span><textarea className="input mono" rows={3} value={extra} onChange={(e) => setExtra(e.target.value)} placeholder="example.com" spellCheck={false} /></label>
        <div className="btns end"><button className="btn" disabled={extra === st.extraDomains}>Сохранить список</button></div>
      </form>

      <div className="sec-row"><h2 className="sec">Трафик с запуска AIRoute</h2><button className="btn" onClick={() => api.resetStats().then(() => api.stats().then(setStats)).catch(() => {})}>Сбросить счётчики</button></div>
      <section className="panel pad">
        <dl className="reads">
          <div><dt>Скачано</dt><dd><b>{fmtBytes(stats?.total_down ?? 0)}</b></dd></div>
          <div><dt>Отправлено</dt><dd><b>{fmtBytes(stats?.total_up ?? 0)}</b></dd></div>
          <div><dt>Соединений сейчас</dt><dd><b>{stats?.active ?? 0}</b></dd></div>
        </dl>
        {!stats?.hosts.length ? <p className="hint">Здесь появятся сайты, которые прошли через прокси.</p> : (
          <table className="tbl">
            <thead><tr><th>Сайт</th><th className="n">Трафик</th><th className="n">Соединений</th></tr></thead>
            <tbody>{stats.hosts.slice(0, 9).map((h) => (
              <tr key={h.host}><td><span className="mono clip">{h.host}</span>{h.errors > 0 && <span className="bad"> ошибок: {h.errors}</span>}<span className="bar" style={{ transform: `scaleX(${Math.max(0.01, (h.up + h.down) / max)})` }} /></td><td className="n">{fmtBytes(h.up + h.down)}</td><td className="n">{h.conns}</td></tr>
            ))}</tbody>
          </table>
        )}
        <button className="link" aria-expanded={log} onClick={() => setLog(!log)}>{log ? "Скрыть журнал соединений" : "Показать журнал соединений"}</button>
        {log && (stats?.log.length ? (
          <table className="tbl log">
            <thead><tr><th>Время</th><th>Сайт</th><th>Прокси</th><th className="n">Трафик</th><th className="n">Длилось</th></tr></thead>
            <tbody>{stats.log.slice(0, 80).map((l, i) => (
              <tr key={i} className={l.error ? "bad" : ""}><td>{new Date(l.ts).toLocaleTimeString("ru-RU")}</td><td className="mono clip">{l.host}</td><td>{l.error ?? l.via}</td><td className="n">{fmtBytes(l.up + l.down)}</td><td className="n">{l.ms < 1000 ? `${l.ms} мс` : `${Math.round(l.ms / 1000)} с`}</td></tr>
            ))}</tbody>
          </table>
        ) : <p className="hint">Соединений пока не было.</p>)}
      </section>
    </main>
  );
}

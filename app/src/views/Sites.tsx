import { useEffect, useState } from "react";
import { api, fmtBytes, on, type Stats } from "../api";
import { CountUp, I, Ico, Switch } from "../ui";
import { act, type ViewProps } from "./common";

function Big({ bytes }: { bytes: number }) {
  const [num, unit] = fmtBytes(bytes).split(" ");
  const v = parseFloat(num.replace(",", "."));
  return <div className="bignum"><span className="v num"><CountUp value={v} dec={v < 10 && unit !== "Б" ? 1 : 0} dur={900} /></span><span className="u">{unit}</span></div>;
}

export default function Sites({ st, setSt }: ViewProps) {
  const [extra, setExtra] = useState(st.extraDomains);
  const [stats, setStats] = useState<Stats | null>(null);
  const [log, setLog] = useState(false);
  useEffect(() => { api.stats().then(setStats).catch(() => {}); return on<Stats>("stats", setStats); }, []);
  const max = Math.max(1, ...(stats?.hosts.map((h) => h.up + h.down) ?? [1]));

  return (
    <div className="page">
      <div className="ph rise" style={{ ["--i" as string]: 0 }}>
        <div><h1>Адреса и трафик</h1><p>Через прокси идут <b>{st.domains.length}</b> адресов и их поддомены</p><p className="period"><Ico d={I.info} />Счётчики идут с запуска AIRoute или с нажатия «Сбросить счётчики»</p></div>
        <button className="btn" onClick={() => api.resetStats().then(() => api.stats().then(setStats))}>Сбросить счётчики</button>
      </div>
      <div className="tgrid">
        <section className="tile stat rise" style={{ ["--i" as string]: 1 }}><span className="eyebrow">Скачано через прокси</span><Big bytes={stats?.total_down ?? 0} /></section>
        <section className="tile stat rise" style={{ ["--i" as string]: 2 }}><span className="eyebrow">Отправлено через прокси</span><Big bytes={stats?.total_up ?? 0} /></section>
        <section className="tile stat rise" style={{ ["--i" as string]: 3 }}>
          <div className="tile-head"><span className="eyebrow">Соединений сейчас</span>{(stats?.active ?? 0) > 0 && <span className="chip st-on"><span className="dot" />живые</span>}</div>
          <div className="bignum"><span className="v num"><CountUp value={stats?.active ?? 0} dur={600} /></span></div>
        </section>

        <section className="tile sites rise" style={{ ["--i" as string]: 4 }}>
          <div className="tile-head" style={{ marginBottom: 6 }}><span className="eyebrow">Сайты через прокси</span></div>
          <div className="colhead" style={{ gridTemplateColumns: "1fr 80px 90px" }}><span>Сайт</span><span>Трафик</span><span>Соединений</span></div>
          {!stats?.hosts.length ? <div className="empty">Пока пусто — здесь появятся сайты, которые пошли через прокси.</div> :
            stats.hosts.slice(0, 9).map((h, i) => (
              <div className="siterow" key={h.host}>
                <div style={{ minWidth: 0 }}><div className="h">{h.host}{h.errors > 0 && <span className="bad"> · ошибок {h.errors}</span>}</div>
                  <div className="bar" style={{ width: `${Math.max(3, ((h.up + h.down) / max) * 100)}%`, animationDelay: `${i * 50}ms` }} /></div>
                <span className="n">{fmtBytes(h.up + h.down)}</span><span className="n">{h.conns}</span>
              </div>
            ))}
        </section>

        <section className="tile groupsbox rise" style={{ ["--i" as string]: 5 }}>
          <span className="eyebrow">Что пускать через прокси</span>
          <div style={{ marginTop: 8 }}>
            {st.groups.map((g) => (
              <div className="grow-row" key={g.id}>
                <div style={{ flex: 1 }}><div className="t">{g.name}</div><div className="d">{g.hint}</div></div>
                <Switch on={!!st.groupsOn[g.id]} onChange={(v) => act(api.set(`group:${g.id}`, v), setSt).catch(() => {})} />
              </div>
            ))}
          </div>
        </section>

        <section className="tile rise" style={{ ["--i" as string]: 6, gridColumn: "span 12" }}>
          <div className="tile-head"><span className="eyebrow">Готовые наборы</span><span className="hint">нажми, чтобы пустить через прокси</span></div>
          <div className="chips" style={{ marginTop: 12 }}>
            {st.presets.map((p) => (
              <button key={p.id} className={`pchip ${st.presetsOn[p.id] ? "on" : ""}`} title={p.domains.join(", ")} onClick={() => act(api.set(`preset:${p.id}`, !st.presetsOn[p.id]), setSt).catch(() => {})}>
                {st.presetsOn[p.id] ? "✓ " : ""}{p.name}
              </button>
            ))}
          </div>
          <div className="tile-head" style={{ marginTop: 16 }}><span className="eyebrow">Свои адреса</span><span className="hint">по одному на строку</span></div>
          <textarea className="input" rows={3} style={{ marginTop: 8 }} value={extra} onChange={(e) => setExtra(e.target.value)} placeholder="perplexity.ai" spellCheck={false} />
          <div style={{ display: "flex", justifyContent: "flex-end", marginTop: 10 }}><button className="btn primary" onClick={() => act(api.setExtra(extra), setSt).catch(() => {})}>Сохранить список</button></div>
        </section>

        <section className="tile loglist rise" style={{ ["--i" as string]: 7 }}>
          <div className="tile-head"><span className="eyebrow">Журнал соединений</span><button className="btn small" onClick={() => setLog(!log)}>{log ? "Скрыть" : "Показать"}</button></div>
          {log && <div style={{ marginTop: 8 }}>
            <div className="colhead log" style={{ gridTemplateColumns: "70px 1fr 140px 70px 60px" }}><span>Время</span><span>Сайт</span><span>Через прокси</span><span>Трафик</span><span>Время ответа</span></div>
            {stats?.log.slice(0, 80).map((l, i) => (
              <div key={i} className={`logrow ${l.error ? "err" : ""}`}>
                <span className="mono" style={{ color: "var(--text-3)" }}>{new Date(l.ts).toLocaleTimeString("ru-RU")}</span>
                <span className="h">{l.host}</span>
                <span>{l.error ?? l.via}</span>
                <span>{fmtBytes(l.up + l.down)}</span>
                <span className="mono">{l.ms < 1000 ? `${l.ms} мс` : `${Math.round(l.ms / 1000)} с`}</span>
              </div>
            ))}
            {!stats?.log.length && <div className="empty">Соединений пока не было.</div>}
          </div>}
        </section>
      </div>
    </div>
  );
}

import { useEffect, useRef, useState } from "react";
import { api, type CheckItem } from "../api";
import { useAppIcons } from "../icons";
import { useLatency } from "../store";
import { AppIcon, CountUp, countryName, errText, FlagCircle, I, Ico, LatencyChart, Meter, Odometer, quality, Sheet, toast } from "../ui";
import { act, type ViewProps } from "./common";

const ST: Record<string, [string, string]> = { on: ["st-on", "через прокси"], direct: ["st-direct", "напрямую"], idle: ["st-idle", "не запущена"] };

function useUptime(since: number) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => { const t = setInterval(() => setNow(Date.now()), 1000); return () => clearInterval(t); }, []);
  if (!since) return "";
  const s = Math.max(0, Math.floor((now - since) / 1000));
  const p = (n: number) => String(n).padStart(2, "0");
  return `в сети ${p(Math.floor(s / 3600))}:${p(Math.floor((s / 60) % 60))}:${p(s % 60)}`;
}

export default function Home({ st, setSt, go }: ViewProps & { go: (t: string) => void }) {
  const pts = useLatency();
  const icons = useAppIcons();
  const hero = useRef<HTMLElement>(null);
  const knob = useRef<HTMLSpanElement>(null);
  const [fx, setFx] = useState<{ id: number; x: number; y: number }[]>([]);
  const [busy, setBusy] = useState(false);
  const [checking, setChecking] = useState(false);
  const [checks, setChecks] = useState<CheckItem[] | null>(null);
  const [checkedAt, setCheckedAt] = useState<number | null>(null);
  const [sheet, setSheet] = useState(false);
  const [speed, setSpeed] = useState<number | null>(() => { const v = localStorage.getItem("speed"); return v ? Number(v) : null; });
  const [speeding, setSpeeding] = useState(false);
  const [, tick] = useState(0);
  useEffect(() => { const t = setInterval(() => tick((x) => x + 1), 30000); return () => clearInterval(t); }, []);
  const uptime = useUptime(st.onSince);

  const active = st.proxies.find((p) => p.active);
  const on = st.on;
  const last = pts.length ? pts[pts.length - 1][1] : null;
  const okPts = pts.map((p) => p[1]).filter((v): v is number => v != null);
  const avg = okPts.length ? Math.round(okPts.reduce((a, b) => a + b, 0) / okPts.length) : null;
  const fails = (() => { let n = 0, prev = false; pts.forEach((p) => { const f = p[1] == null; if (f && !prev) n++; prev = f; }); return n; })();
  const [qcls, qtext] = quality(last);
  const country = st.country;
  const cname = countryName(country) || active?.name || "—";

  const power = async () => {
    if (!st.proxies.length) { toast("Сначала добавьте прокси.", "err"); go("proxies"); return; }
    if (busy) return;
    const h = hero.current!.getBoundingClientRect(), k = knob.current!.getBoundingClientRect();
    const id = Date.now();
    setFx((f) => [...f, { id, x: k.left + k.width / 2 - h.left, y: k.top + k.height / 2 - h.top }]);
    setTimeout(() => setFx((f) => f.filter((x) => x.id !== id)), 1300);
    setBusy(true);
    await act(api.set("togglePower", null), setSt).catch(() => {});
    setBusy(false);
  };

  const runCheck = async () => {
    setChecking(true);
    try {
      const items = await api.checks();
      setChecks(items);
      setCheckedAt(Date.now());
      if (items.some((i) => i.status === "fail")) setSheet(true);
    } catch (e) { toast(errText(e), "err"); }
    setChecking(false);
  };
  const runSpeed = async () => {
    setSpeeding(true);
    try { const v = await api.speed(); setSpeed(v); localStorage.setItem("speed", String(v)); }
    catch (e) { toast(errText(e), "err"); }
    setSpeeding(false);
  };

  const okCount = checks?.filter((c) => c.status === "ok").length ?? 0;
  const ago = checkedAt ? Math.round((Date.now() - checkedAt) / 60000) : null;
  const appsOn = st.apps.filter((a) => a.running && a.routed).length;

  return (
    <main className="bento">
      <section ref={hero} className="tile hero rise" style={{ ["--i" as string]: 0 }}>
        <div className="bgfx"><div className="dots" /><div className="glow" /><div className="rings"><i /><i /><i /></div></div>
        <div className="tile-head">
          <span className="eyebrow">Статус</span>
          <span className="live uptime"><span className="dot" />{on ? uptime : st.proxies.length ? "не защищено" : "нет прокси"}</span>
        </div>
        <div className="status-word"><span className="w-on">Включено</span><span className="w-off">Выключено</span></div>
        <p className="sub">{on ? <><b>ИИ-программы</b> идут через прокси, остальное — напрямую</> : <>Системная маршрутизация AIRoute не активна</>}</p>
        <div className="route">
          <div className="node"><span className="n"><Ico d={I.pc} /></span><em>Этот ПК</em></div>
          <div className="link"><i /></div>
          <div className="node"><span className="n flagmini" style={{ background: "none" }}><FlagCircle code={country} size={30} /></span><em>{country ? cname : active?.name ?? "прокси"}</em></div>
          <div className="link"><i /></div>
          <div className="node"><span className="n ai"><Ico d={I.star} /></span><em>ИИ-сервисы</em></div>
        </div>
        <button className="power" onClick={power} aria-pressed={on} title={on ? "Выключить" : "Включить"} style={busy ? { opacity: 0.85 } : undefined}>
          <span className="track"><span className="lbl on">ВКЛ</span><span className="lbl off">ВЫКЛ</span></span>
          <span className="knob" ref={knob}><svg viewBox="0 0 24 24"><path d="M12 3.5v8" /><path d="M6.6 6.8a7.5 7.5 0 1 0 10.8 0" /></svg></span>
        </button>
        {fx.map((f) => (
          <span key={f.id}>
            <span className="wave" style={{ left: f.x, top: f.y }} />
            <span className="wave w2" style={{ left: f.x, top: f.y }} />
            <span className="flash" style={{ ["--fx" as string]: `${f.x}px`, ["--fy" as string]: `${f.y}px` }} />
          </span>
        ))}
      </section>

      <section className={`tile proxy rise ${checking ? "scanning" : ""}`} style={{ ["--i" as string]: 1 }}>
        <div className="scan" />
        {country && <div className="wm">{country}</div>}
        <div className="tile-head">
          <span className="eyebrow">Активный прокси
            {active && <span className="chip" style={{ textTransform: "none", letterSpacing: 0, fontFamily: "var(--f-ui)" }}>{active.name}</span>}
            {st.failover && st.proxies.length > 1 && <span className="chip" style={{ textTransform: "none", letterSpacing: 0, fontFamily: "var(--f-ui)" }}>запасных: {st.proxies.length - 1}</span>}
          </span>
        </div>
        {active ? (
          <div className="main">
            <FlagCircle code={country} size={62} />
            <div style={{ minWidth: 0 }}>
              <div className="country">{cname}</div>
              <div className="meta"><span className="tag">{active.scheme.toUpperCase()}</span><span className="ip mono">{st.ip || "IP узнаю при проверке"}</span></div>
            </div>
            <div className="actions">
              <button className="btn primary" onClick={runCheck} disabled={checking}><Ico d={I.shield} />Проверить прокси</button>
              <span className={`check-res ${checks && okCount === checks.length ? "ok" : ""}`} style={{ cursor: checks ? "pointer" : undefined }} onClick={() => checks && setSheet(true)}>
                {checking ? <><span className="spin" />Проверяю адреса…</>
                  : checks ? (okCount === checks.length ? `✓ Всё работает · ${okCount} из ${checks.length}` : <span className="bad">✕ Есть проблемы · подробнее</span>)
                  : "Ещё не проверялся"}
                {!checking && ago != null && <span style={{ color: "var(--text-3)" }}>· {ago ? `${ago} мин назад` : "только что"}</span>}
              </span>
            </div>
          </div>
        ) : (
          <div className="main"><div><div className="country">Нет прокси</div><div className="meta">Добавьте HTTP, SOCKS5 или ссылку vless://</div></div>
            <div className="actions"><button className="btn primary" onClick={() => go("proxies")}><Ico d={I.plus} />Добавить прокси</button></div></div>
        )}
      </section>

      <section className="tile latency rise" style={{ ["--i" as string]: 2 }}>
        <div className="tile-head"><span className="eyebrow">Задержка</span><span className={`chip ${qcls}`}><span className="dot" />{qtext}</span></div>
        <div className="bignum"><span className="v">{last != null ? <Odometer value={last} /> : "—"}</span><span className="u">мс</span></div>
        <div className="lfoot foot"><span>в среднем <b className="mono" style={{ color: "var(--text)" }}>{avg ?? "—"}</b> мс</span>
          <span className="bars">{[0, 1, 2, 3].map((i) => <i key={i} style={{ opacity: last == null ? 0.15 : i < (last < 250 ? 4 : last < 600 ? 3 : 2) ? 1 : 0.25 }} />)}</span></div>
      </section>

      <section className="tile speed rise" style={{ ["--i" as string]: 3 }}>
        <span className="eyebrow">Скорость</span>
        <div className="bignum"><span className="v">{speed != null ? <CountUp value={speed} dec={1} /> : "—"}</span><span className="u">Мбит/с</span></div>
        <Meter value={speed} />
        <button className="btn" onClick={runSpeed} disabled={speeding || !st.proxies.length}>{speeding ? <><span className="spin" />Замер…</> : <><Ico d={I.gauge} />Скорость</>}</button>
      </section>

      <section className="tile chart rise" style={{ ["--i" as string]: 4 }}>
        <div className="tile-head">
          <span className="eyebrow">Задержка · 10 минут</span>
          <span className="legend">{fails > 0 && <span className="k"><span className="swatch" />нет связи ×{fails}</span>}<span className="k mono" style={{ color: "var(--text-3)" }}>каждые 5 с</span></span>
        </div>
        <div className="plotbox"><LatencyChart points={pts} /></div>
      </section>

      <section className="tile apps rise" style={{ ["--i" as string]: 5, cursor: "pointer" }} onClick={() => go("apps")}>
        <div className="tile-head"><span className="eyebrow">Программы</span><span className="count">{on ? <><b>{appsOn}</b> из {st.apps.length} через прокси</> : "системный прокси не активен"}</span></div>
        <div className="row">
          {st.apps.map((a, i) => {
            const s = !a.running ? "idle" : a.routed ? "on" : "direct";
            const [cls, label] = ST[s];
            return (
              <div key={a.id} className={`app ${cls}`} style={{ animation: `pop .6s var(--spring) ${i * 45}ms backwards` }}>
                <div className="ico-wrap"><AppIcon id={a.id} name={a.name} icon={icons[a.id]} size={54} /><span className="badge" /></div>
                <span className="nm">{a.name}</span><span className="s">{label}</span>
              </div>
            );
          })}
        </div>
      </section>

      <Sheet open={sheet} onClose={() => setSheet(false)}>
        <h3>Проверка прокси</h3>
        <ul className="checks">
          {checks?.map((c) => (
            <li key={c.id}>
              <span className={`ck ${c.status}`}>{c.status === "ok" ? "✓" : c.status === "warn" ? "!" : "✕"}</span>
              <span className="nm">{c.name}</span>
              <span className="tx">{c.id === "country" && c.status !== "warn" && <FlagCircle code={c.text.slice(0, 2)} size={16} />}{c.id === "country" ? `${c.text} ${countryName(c.text.slice(0, 2))}` : c.text}</span>
              <span className="ms">{c.ms != null ? `${c.ms} мс` : ""}</span>
            </li>
          ))}
        </ul>
        <div style={{ marginTop: 16, display: "flex", justifyContent: "flex-end" }}><button className="btn" onClick={() => setSheet(false)}>Закрыть</button></div>
      </Sheet>
    </main>
  );
}

import { useEffect, useState } from "react";
import { api, type CheckItem } from "../api";
import { useAppIcons, useInstalled } from "../icons";
import { PowerSwitch } from "../PowerSwitch";
import { useLatency } from "../store";
import { AppIcon, countryName, errText, Flag, fmtNum, I, Ico, LatencyChart, quality, Sheet, toast } from "../ui";
import { act, appStatus, isInstalled, isRouted, listText, ROUTE, type ViewProps } from "./common";

function useUptime(since: number) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => { const t = setInterval(() => setNow(Date.now()), 1000); return () => clearInterval(t); }, []);
  if (!since) return "";
  const s = Math.max(0, Math.floor((now - since) / 1000));
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(Math.floor(s / 3600))}:${p(Math.floor((s / 60) % 60))}:${p(s % 60)}`;
}

export function CheckList({ items }: { items: CheckItem[] }) {
  return (
    <ul className="checks">
      {items.map((c) => (
        <li key={c.id}>
          <span className={`ck ${c.status}`}><Ico d={c.status === "ok" ? I.check : c.status === "warn" ? I.alert : I.x} /></span>
          <span className="nm">{c.name}</span>
          <span className="tx">{c.id === "country" && c.status === "ok" ? countryName(c.text.slice(0, 2)) : c.text}</span>
          <span className="ms">{c.ms != null ? `${c.ms} мс` : ""}</span>
        </li>
      ))}
    </ul>
  );
}

export default function Home({ st, setSt, go, openSetup }: ViewProps & { go: (t: string) => void; openSetup: () => void }) {
  const pts = useLatency();
  const icons = useAppIcons();
  const installed = useInstalled();
  const [checking, setChecking] = useState(false);
  const [checks, setChecks] = useState<CheckItem[] | null>(null);
  const [checkedAt, setCheckedAt] = useState<number | null>(null);
  const [sheet, setSheet] = useState(false);
  const [speed, setSpeed] = useState<number | null>(() => { const v = localStorage.getItem("speed"); return v ? Number(v) : null; });
  const [speeding, setSpeeding] = useState(false);
  const uptime = useUptime(st.onSince);

  const active = st.proxies.find((p) => p.active);
  const last = pts.length ? pts[pts.length - 1][1] : undefined;
  const okPts = pts.map((p) => p[1]).filter((v): v is number => v != null);
  const avg = okPts.length ? Math.round(okPts.reduce((a, b) => a + b, 0) / okPts.length) : null;
  const [qcls, qtext] = quality(last);
  const place = countryName(st.country) || active?.name || "";
  const routed = st.apps.filter((a) => isRouted(st, ROUTE[a.id]) && isInstalled(a, installed)).map((a) => a.name);
  const services = st.presets.filter((p) => p.id !== "cursor" && st.presetsOn[p.id]).length + (st.groupsOn.other ? 1 : 0);
  const failed = checks?.filter((c) => c.status === "fail").length ?? 0;
  const ago = checkedAt ? Math.round((Date.now() - checkedAt) / 60000) : null;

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

  if (!active) {
    return (
      <main className="page start">
        <h1>Добавьте прокси, чтобы начать</h1>
        <p>AIRoute пустит через него Claude, ChatGPT и другие ИИ-программы. Остальные сайты и программы будут работать как раньше.</p>
        <div className="btns"><button className="btn primary big" onClick={openSetup}>Начать настройку</button><button className="btn big" onClick={() => go("proxies")}>Добавить вручную</button></div>
      </main>
    );
  }

  return (
    <main className="page home">
      <section className="panel status">
        <div>
          <h1>{st.on ? "Включено" : "Выключено"}</h1>
          <p>{!st.on ? "Программы идут напрямую, без прокси." : routed.length ? `${listText(routed)} ${routed.length > 1 ? "идут" : "идёт"} через прокси. Всё, что вы не выбрали, работает напрямую.` : services ? "Через прокси идут только выбранные сервисы." : "Прокси включён, но ни одна программа не выбрана."}</p>
          {st.on && uptime && <p className="uptime">Работает {uptime}</p>}
        </div>
        <PowerSwitch on={st.on} onToggle={() => act(api.set("togglePower", null), setSt).catch(() => {})} />
      </section>

      <section className="panel conn">
        <header>
          <Flag code={st.country} />
          <div className="grow">
            <h2>{place}</h2>
            <p>{active.scheme.toUpperCase()}{st.ip ? <>, <span className="mono">{st.ip}</span></> : ", IP появится после проверки"}</p>
          </div>
          <button className="btn" onClick={runCheck} disabled={checking}>{checking ? <><span className="spin" />Проверяю</> : "Проверить"}</button>
        </header>
        {checks && !checking && (
          <button className={`check-res ${failed ? "bad" : "good"}`} onClick={() => setSheet(true)}>
            <Ico d={failed ? I.alert : I.check} />{failed ? `Есть проблемы: ${failed}` : "Всё работает"}{ago != null && `, ${ago ? `${ago} мин назад` : "только что"}`}<span className="more">Подробнее</span>
          </button>
        )}
        <dl className="reads">
          <div><dt>Задержка</dt><dd>{last != null && <><b>{last}</b> мс</>}<span className={`st ${qcls}`}>{qtext}</span></dd></div>
          <div><dt>В среднем</dt><dd>{avg != null ? <><b>{avg}</b> мс</> : <span className="st">пока нет</span>}</dd></div>
          <div><dt>Скорость</dt><dd>{speed != null && !speeding && <><b>{fmtNum(speed, 1)}</b> Мбит/с</>}<button className="link" onClick={runSpeed} disabled={speeding}>{speeding ? "Измеряю…" : speed != null ? "Ещё раз" : "Измерить"}</button></dd></div>
        </dl>
        <div className="plotbox"><LatencyChart points={pts} /></div>
      </section>

      <section className="panel applist">
        <header><h2 className="grow">Программы</h2><button className="btn" onClick={() => go("apps")}>Настроить</button></header>
        <ul>
          {st.apps.map((a) => {
            const [cls, label] = appStatus(a, installed);
            return <li key={a.id} className={cls === "st-idle" ? "idle" : ""}><AppIcon id={a.id} icon={icons[a.id]} size={36} /><span className="nm">{a.name}</span><span className={`st ${cls}`}>{label}</span></li>;
          })}
          {services > 0 && <li><AppIcon id="other" size={36} /><span className="nm">Ещё сервисы</span><span className={`st ${st.on ? "st-on" : "st-idle"}`}>выбрано: {services}</span></li>}
        </ul>
      </section>

      <Sheet open={sheet} onClose={() => setSheet(false)} title="Проверка прокси">
        {checks && <CheckList items={checks} />}
        <div className="btns end"><button className="btn" onClick={() => setSheet(false)}>Закрыть</button></div>
      </Sheet>
    </main>
  );
}

import { api } from "./api";
import { useAppState, useLatency, useTheme } from "./store";
import { countryName, errText, Flag, quality, Switch, toast, Toasts } from "./ui";

export default function Mini() {
  const [st, setSt] = useAppState();
  useTheme(st?.theme);
  const pts = useLatency();
  if (!st) return null;
  const active = st.proxies.find((p) => p.active);
  const last = pts.length ? pts[pts.length - 1][1] : undefined;
  const [qcls, qtext] = quality(last);
  const toggle = () => { api.set("togglePower", null).then((r) => setSt(r.state)).catch((e) => toast(errText(e), "err")); };
  return (
    <div className="win">
      <main className="mini" data-tauri-drag-region>
        <div className="mini-top" data-tauri-drag-region><h1 data-tauri-drag-region>{st.on ? "Включено" : "Выключено"}</h1><Switch label="Прокси для программ" on={st.on} onChange={toggle} /></div>
        <p>{active ? <><Flag code={st.country} size={18} />{countryName(st.country) || active.name}</> : "Прокси не добавлен"}</p>
        {active && <p>{last != null ? `Задержка ${last} мс` : "Задержка"}<span className={`st ${qcls}`}>{qtext}</span></p>}
        <div className="mini-foot">
          {st.proxies.length > 1 && <select className="input" aria-label="Активный прокси" value={st.active ?? ""} onChange={(e) => api.setActive(e.target.value).then((r) => setSt(r.state)).catch((x) => toast(errText(x), "err"))}>{st.proxies.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</select>}
          <button className="btn" onClick={() => api.showMain()}>Открыть AIRoute</button>
        </div>
      </main>
      <Toasts />
    </div>
  );
}

import { api } from "./api";
import { useAppState, useLatency, useTheme } from "./store";
import { countryName, errText, FlagCircle, Odometer, quality, Sky, toast, Toasts } from "./ui";

export default function Mini() {
  const [st, setSt] = useAppState();
  useTheme(st?.theme);
  const pts = useLatency();
  if (!st) return null;
  const active = st.proxies.find((p) => p.active);
  const last = pts.length ? pts[pts.length - 1][1] : null;
  const [qcls, qtext] = quality(last);
  return (
    <div className={`win ${st.on ? "" : "off"}`}>
      <Sky />
      <div className="mini" data-tauri-drag-region>
        <section className="tile" data-tauri-drag-region>
          <div className="tile-head" data-tauri-drag-region>
            <span className="eyebrow">AIRoute</span>
            <button className={`sw ${st.systemPAC ? "on" : ""}`} onClick={() => api.set("power", !st.systemPAC).then((r) => setSt(r.state)).catch((e) => toast(errText(e), "err"))} />
          </div>
          <div className={`mword ${st.on ? "on" : ""}`}>{st.systemPAC ? "Включено" : "Выключено"}</div>
          <div className="mline"><FlagCircle code={st.country} size={18} />{active ? `${countryName(st.country) || active.name}` : "прокси не добавлен"}</div>
          <div className="mline">Задержка: <b className="num" style={{ color: "var(--text)" }}>{last != null ? <Odometer value={last} /> : "—"}</b> мс <span className={`chip ${qcls}`}><span className="dot" />{qtext}</span></div>
          <div className="mfoot">
            {st.proxies.length > 1 && <select className="input" value={st.active ?? ""} onChange={(e) => api.setActive(e.target.value).then((r) => setSt(r.state))}>{st.proxies.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</select>}
            <button className="btn small primary" onClick={() => api.showMain()}>Открыть</button>
          </div>
        </section>
      </div>
      <Toasts />
    </div>
  );
}

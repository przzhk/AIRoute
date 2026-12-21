import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, on } from "./api";
import logo from "./assets/logo.svg";
import Setup from "./Setup";
import { useAppState, useTheme } from "./store";
import { errText, I, Ico, toast, Toasts } from "./ui";
import Home from "./views/Home";
import Proxies from "./views/Proxies";
import Apps from "./views/Apps";
import Sites from "./views/Sites";
import Settings from "./views/Settings";

const TABS = [
  ["home", "Главная", I.home],
  ["proxies", "Прокси", I.proxy],
  ["apps", "Программы", I.apps],
  ["sites", "Адреса и трафик", I.traffic],
  ["settings", "Настройки", I.settings],
] as const;
export type Tab = (typeof TABS)[number][0];

export default function App() {
  const [st, setSt] = useAppState();
  useTheme(st?.theme);
  const [tab, setTab] = useState<Tab>("home");
  const win = getCurrentWindow();
  const [upd, setUpd] = useState<string | null>(null);
  const [updating, setUpdating] = useState(false);
  useEffect(() => on<{ version: string }>("update", (u) => setUpd(u.version)), []);

  // Мастер открывается сам только при первом запуске. Решаем один раз: прокси появится уже на первом шаге.
  const [setup, setSetup] = useState<boolean | null>(null);
  const first = !!st && !st.setupDone && !st.proxies.length;
  const loaded = !!st;
  useEffect(() => { if (loaded) setSetup((s) => s ?? first); }, [loaded]);
  const inSetup = setup ?? first;
  const closeSetup = () => {
    setSetup(false);
    setTab("home");
    api.set("setupDone", true).then((r) => setSt(r.state)).catch(() => {});
  };
  const openSetup = () => setSetup(true);

  return (
    <div className="win">
      <header className={`titlebar ${upd ? "has-upd" : ""}`} data-tauri-drag-region onDoubleClick={(e) => (e.target as HTMLElement).dataset.tauriDragRegion !== undefined && win.toggleMaximize()}>
        <div className="brand" data-tauri-drag-region><img src={logo} alt="" draggable={false} />AIRoute</div>
        {st && !inSetup ? (
          <nav className="nav" aria-label="Разделы">
            {TABS.map(([id, label, icon]) => (
              <button key={id} aria-current={tab === id ? "page" : undefined} onClick={() => setTab(id)}><Ico d={icon} />{label}</button>
            ))}
          </nav>
        ) : <span data-tauri-drag-region />}
        <div className="winbtns">
          {upd && !inSetup && <button className="updpill" disabled={updating} title={`Скачать и установить AIRoute ${upd}`} onClick={() => { setUpdating(true); api.installUpdate().catch((e) => { setUpdating(false); toast(errText(e), "err"); }); }}>{updating ? "Обновляю…" : "Обновить"}</button>}
          {!inSetup && <button title="Мини-окно" aria-label="Мини-окно" onClick={() => api.toggleMini()}><svg viewBox="0 0 16 16"><rect x="2" y="3" width="12" height="10" rx="2" /><rect x="8" y="8" width="4.5" height="3.5" rx=".8" fill="currentColor" stroke="none" /></svg></button>}
          <button title="Свернуть" aria-label="Свернуть" onClick={() => win.minimize()}><svg viewBox="0 0 16 16"><path d="M3.5 8h9" /></svg></button>
          <button className="x" title="Скрыть в трей" aria-label="Скрыть в трей" onClick={() => win.hide()}><svg viewBox="0 0 16 16"><path d="m4 4 8 8M12 4l-8 8" /></svg></button>
        </div>
      </header>
      {st?.relayError && <div className="callout" role="alert"><Ico d={I.alert} />{st.relayError.replace(/\.$/, "")}. Проверьте настройки сети.</div>}
      {!st ? null
        : inSetup ? <Setup st={st} setSt={setSt} onClose={closeSetup} />
        : tab === "home" ? <Home st={st} setSt={setSt} go={(t) => setTab(t as Tab)} openSetup={openSetup} />
        : tab === "proxies" ? <Proxies st={st} setSt={setSt} />
        : tab === "apps" ? <Apps st={st} setSt={setSt} />
        : tab === "sites" ? <Sites st={st} setSt={setSt} />
        : <Settings st={st} setSt={setSt} openSetup={openSetup} />}
      <Toasts />
    </div>
  );
}

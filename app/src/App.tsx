import { AnimatePresence, motion } from "motion/react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, on } from "./api";
import logo from "./assets/logo.svg";
import { useAppState, useTheme } from "./store";
import { errText, I, Ico, Sky, toast, Toasts, useSpotlight } from "./ui";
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

function Nav({ tab, setTab }: { tab: Tab; setTab: (t: Tab) => void }) {
  const nav = useRef<HTMLElement>(null);
  const [pill, setPill] = useState({ left: 4, width: 0 });
  const place = (el?: HTMLElement | null) => {
    const a = el ?? nav.current?.querySelector<HTMLElement>("a.on");
    if (a) setPill({ left: a.offsetLeft, width: a.offsetWidth });
  };
  useLayoutEffect(() => { document.fonts.ready.then(() => place()); place(); }, [tab]);
  return (
    <nav className="nav" ref={nav} onMouseLeave={() => place()}>
      <span className="pill" style={{ left: pill.left, width: pill.width }} />
      {TABS.map(([id, label, icon]) => (
        <a key={id} className={tab === id ? "on" : ""} onClick={() => setTab(id)} onMouseEnter={(e) => place(e.currentTarget)}>
          <Ico d={icon} />{label}
        </a>
      ))}
    </nav>
  );
}

export default function App() {
  const [st, setSt] = useAppState();
  useTheme(st?.theme);
  useSpotlight();
  const [tab, setTab] = useState<Tab>("home");
  const win = getCurrentWindow();
  const off = !!st && !st.on;
  const [upd, setUpd] = useState<string | null>(null);
  const [updating, setUpdating] = useState(false);
  useEffect(() => on<{ version: string }>("update", (u) => setUpd(u.version)), []);

  return (
    <div className={`win ${off ? "off" : ""}`}>
      <Sky />
      <header className={`titlebar ${upd ? "has-upd" : ""}`} data-tauri-drag-region onDoubleClick={(e) => (e.target as HTMLElement).dataset.tauriDragRegion !== undefined && win.toggleMaximize()}>
        <div className="brand" data-tauri-drag-region><img className="mark" src={logo} alt="" draggable={false} />AIRoute <small>{st?.version ?? ""}</small></div>
        <Nav tab={tab} setTab={setTab} />
        <div className="winbtns">
          {upd && <button className={`updpill ${updating ? "busy" : ""}`} disabled={updating} title={`Скачать и установить AIRoute ${upd}`} onClick={() => { setUpdating(true); api.installUpdate().catch((e) => { setUpdating(false); toast(errText(e), "err"); }); }}>
            <svg viewBox="0 0 16 16"><path d="M8 2.5v8M4.5 7 8 10.5 11.5 7M3 13.5h10" /></svg>{updating ? "Обновляю…" : "Обновить"}</button>}
          <button title="Мини-окно" onClick={() => api.toggleMini()}><svg viewBox="0 0 16 16"><rect x="2" y="3" width="12" height="10" rx="2" /><rect x="8" y="8" width="4.5" height="3.5" rx=".8" fill="currentColor" stroke="none" /></svg></button>
          <button title="Свернуть" onClick={() => win.minimize()}><svg viewBox="0 0 16 16"><path d="M3.5 8h9" /></svg></button>
          <button className="x" title="Скрыть в трей" onClick={() => win.hide()}><svg viewBox="0 0 16 16"><path d="m4 4 8 8M12 4l-8 8" /></svg></button>
        </div>
      </header>
      {st?.relayError && <div className="callout warn" style={{ margin: "0 16px 8px" }}><Ico d={I.info} />{st.relayError.replace(/\.$/, "")}. Настройки системы не менялись, программы идут напрямую. Перезапустите AIRoute.</div>}
      <div className="content">
        <AnimatePresence mode="wait">
          <motion.div key={tab} style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}
            initial={{ opacity: 1 }} animate={{ opacity: 1 }} exit={{ opacity: 0, y: -8, filter: "blur(6px)", transition: { duration: 0.18 } }}>
            {!st ? null
              : tab === "home" ? <Home st={st} setSt={setSt} go={(t) => setTab(t as Tab)} />
              : tab === "proxies" ? <Proxies st={st} setSt={setSt} />
              : tab === "apps" ? <Apps st={st} setSt={setSt} />
              : tab === "sites" ? <Sites st={st} setSt={setSt} />
              : <Settings st={st} setSt={setSt} />}
          </motion.div>
        </AnimatePresence>
      </div>
      <Toasts />
    </div>
  );
}

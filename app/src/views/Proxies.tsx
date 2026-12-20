import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import { errText, I, Ico, Odometer, Switch, toast } from "../ui";
import { act, type ViewProps } from "./common";

const spring = { type: "spring", stiffness: 420, damping: 32 } as const;

export default function Proxies({ st, setSt }: ViewProps) {
  const [raw, setRaw] = useState("");
  const [name, setName] = useState("");
  const [prev, setPrev] = useState<{ ok: boolean; text: string } | null>(null);
  const [pings, setPings] = useState<Record<string, number | null | "…">>({});
  const [edit, setEdit] = useState<string | null>(null);
  const [editName, setEditName] = useState("");

  useEffect(() => {
    if (!raw.trim()) return setPrev(null);
    const t = setTimeout(() => api.parse(raw).then((p) => setPrev({ ok: true, text: `Понял так: ${p.display}` })).catch((e) => setPrev({ ok: false, text: errText(e) })), 220);
    return () => clearTimeout(t);
  }, [raw]);

  const add = () => act(api.addProxy(raw, name), setSt).then(() => { setRaw(""); setName(""); toast("Прокси добавлен"); }).catch(() => {});
  const ping = async (id: string) => {
    setPings((p) => ({ ...p, [id]: "…" }));
    try { const ms = await api.ping(id); setPings((p) => ({ ...p, [id]: ms })); }
    catch (e) { setPings((p) => ({ ...p, [id]: null })); toast(errText(e), "err"); }
  };

  return (
    <div className="page">
      <div className="ph rise" style={{ ["--i" as string]: 0 }}>
        <div><h1>Прокси</h1><p>{st.proxies.length ? <><b>{st.proxies.length}</b> {st.proxies.length === 1 ? "прокси" : "прокси"} · активный — {st.proxies.find((p) => p.active)?.name}</> : "Добавьте свой прокси или VLESS-сервер"}</p></div>
        {st.proxies.length > 0 && <button className="btn" onClick={() => st.proxies.forEach((p) => ping(p.id))}><Ico d={I.refresh} className="ic" />Пинг всех</button>}
      </div>

      <section className="tile addbox rise" style={{ ["--i" as string]: 1 }}>
        <span className="eyebrow">Добавить</span>
        <div className="addrow">
          <input className="input mono" value={raw} onChange={(e) => setRaw(e.target.value)} spellCheck={false}
            placeholder="адрес:порт:логин:пароль · socks5://… · vless://…" onKeyDown={(e) => e.key === "Enter" && prev?.ok && add()} />
          <input className="input name" value={name} onChange={(e) => setName(e.target.value)} placeholder="Название" />
          <button className="btn primary" disabled={!prev?.ok} onClick={add}><Ico d={I.plus} />Добавить</button>
        </div>
        <div className={`prev ${prev ? (prev.ok ? "good" : "bad") : ""}`}>{prev ? prev.text : <span className="hint">HTTP(S), SOCKS5 или ссылка vless:// с твоего сервера (Reality, TLS, WebSocket, gRPC)</span>}</div>
      </section>

      <div className="sec rise" style={{ ["--i" as string]: 2 }}><h2>Мои прокси</h2><span>Карандаш у названия — переименовать</span></div>
      <div className="plist">
        <AnimatePresence initial={false}>
          {st.proxies.map((p, i) => {
            const pv = pings[p.id];
            return (
              <motion.section key={p.id} layout transition={spring} initial={{ opacity: 0, y: 14, scale: 0.98 }} animate={{ opacity: 1, y: 0, scale: 1 }} exit={{ opacity: 0, x: -30, scale: 0.96 }}
                className={`tile pcard ${p.active ? "active" : ""}`}>
                <button className={`radio ${p.active ? "on" : ""}`} title="Сделать активным" onClick={() => act(api.setActive(p.id), setSt).catch(() => {})} />
                <div style={{ minWidth: 0 }}>
                  {edit === p.id ? (
                    <input className="input" style={{ height: 32 }} autoFocus value={editName} onChange={(e) => setEditName(e.target.value)}
                      onBlur={() => { setEdit(null); if (editName.trim() && editName !== p.name) act(api.updateProxy(p.id, "", editName), setSt).catch(() => {}); }}
                      onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()} />
                  ) : (
                    <div className="pname" onDoubleClick={() => { setEdit(p.id); setEditName(p.name); }}>
                      {p.name}
                      <button className="renb" title="Переименовать" onClick={() => { setEdit(p.id); setEditName(p.name); }}><Ico d={I.pen} /></button>
                      {p.incomplete && <span className="chip st-direct" title="После загрузки настроек без паролей">нужен пароль: добавьте заново</span>}
                      {p.active ? <span className="chip st-on"><span className="dot" />активный</span> : st.failover ? <span className="chip">запасной {i}</span> : null}
                    </div>
                  )}
                  <div className="paddr">{p.display}</div>
                </div>
                <span className="tag">{p.scheme.toUpperCase()}</span>
                <span className="pping">{pv === "…" ? <span className="spin" style={{ display: "inline-block" }} /> : pv === null ? <span className="bad" style={{ fontSize: 12 }}>нет связи</span> : pv !== undefined ? <><Odometer value={pv} /><small>мс</small></> : null}</span>
                <div className="icons">
                  <button className="ib" title="Пинг" onClick={() => ping(p.id)}><Ico d={I.gauge} /></button>
                  <button className="ib" title="Выше" disabled={i === 0} onClick={() => act(api.moveProxy(p.id, true), setSt).catch(() => {})}><Ico d={I.up} /></button>
                  <button className="ib" title="Ниже" disabled={i === st.proxies.length - 1} onClick={() => act(api.moveProxy(p.id, false), setSt).catch(() => {})}><Ico d={I.down} /></button>
                  <button className="ib del" title="Удалить" onClick={async () => { if (await ask(`Удалить прокси «${p.name}»?`, { title: "AIRoute", kind: "warning" })) act(api.removeProxy(p.id), setSt).catch(() => {}); }}><Ico d={I.x} /></button>
                </div>
              </motion.section>
            );
          })}
        </AnimatePresence>
        {!st.proxies.length && <div className="empty">Здесь появятся твои прокси.</div>}
      </div>

      <section className="tile optrow rise" style={{ ["--i" as string]: 4, marginTop: 14 }}>
        <span className="oi" style={{ width: 40, height: 40, borderRadius: 12, display: "grid", placeItems: "center", background: "var(--glass-2)" }}><Ico d={I.shield} /></span>
        <div className="grow"><div className="t">Запасные прокси</div><div className="d">Если активный не отвечает, AIRoute сам переходит на следующий по списку и присылает уведомление</div></div>
        <Switch on={st.failover} onChange={(v) => act(api.set("failover", v), setSt).catch(() => {})} label="Запасные прокси" />
      </section>
    </div>
  );
}

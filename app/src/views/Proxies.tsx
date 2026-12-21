import { useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import { ProxyFields, useProxyDraft } from "../ProxyFields";
import { errText, I, Ico, Switch, toast } from "../ui";
import { act, type ViewProps } from "./common";

export default function Proxies({ st, setSt }: ViewProps) {
  const draft = useProxyDraft();
  const [name, setName] = useState("");
  const [pings, setPings] = useState<Record<string, number | null | "…">>({});
  const [edit, setEdit] = useState<string | null>(null);
  const [editName, setEditName] = useState("");

  const add = () => act(api.addProxy(draft.raw, name), setSt).then(() => { draft.reset(); setName(""); toast("Прокси добавлен"); }).catch(() => {});
  const ping = async (id: string) => {
    setPings((p) => ({ ...p, [id]: "…" }));
    try { const ms = await api.ping(id); setPings((p) => ({ ...p, [id]: ms })); }
    catch (e) { setPings((p) => ({ ...p, [id]: null })); toast(errText(e), "err"); }
  };
  const rename = (id: string, old: string) => {
    setEdit(null);
    if (editName.trim() && editName !== old) act(api.updateProxy(id, "", editName), setSt).catch(() => {});
  };

  return (
    <main className="page">
      <header className="ph">
        <div><h1>Прокси</h1><p>{st.proxies.length ? "Программы идут через отмеченный прокси." : "Здесь появятся ваши прокси и серверы VLESS."}</p></div>
        {st.proxies.length > 0 && <button className="btn" onClick={() => st.proxies.forEach((p) => ping(p.id))}><Ico d={I.refresh} />Проверить все</button>}
      </header>

      {st.proxies.length > 0 && (
        <section className="panel rows">
          {st.proxies.map((p, i) => {
            const pv = pings[p.id];
            return (
              <div key={p.id} className="row">
                <button className="radio" role="radio" aria-checked={p.active} aria-label={`Использовать «${p.name}»`} title="Использовать этот прокси" onClick={() => !p.active && act(api.setActive(p.id), setSt).catch(() => {})} />
                <div className="grow">
                  {edit === p.id ? (
                    <input className="input" aria-label="Название прокси" autoFocus value={editName} onChange={(e) => setEditName(e.target.value)} onBlur={() => rename(p.id, p.name)}
                      onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") setEdit(null); }} />
                  ) : (
                    <div className="t">{p.name}
                      <span className={`st ${p.active ? "st-on" : "st-idle"}`}>{p.active ? "используется" : st.failover ? `запасной ${i}` : ""}</span>
                      {p.incomplete && <span className="st st-direct" title="Настройки загружены без паролей">нужен пароль, добавьте заново</span>}
                    </div>
                  )}
                  <div className="d mono clip">{p.display}</div>
                </div>
                <span className="pping">{pv === "…" ? <span className="spin" /> : pv === null ? <span className="bad">нет связи</span> : pv !== undefined ? `${pv} мс` : null}</span>
                <div className="icons">
                  <button className="ib" title="Проверить связь" aria-label="Проверить связь" onClick={() => ping(p.id)}><Ico d={I.gauge} /></button>
                  <button className="ib" title="Переименовать" aria-label="Переименовать" onClick={() => { setEdit(p.id); setEditName(p.name); }}><Ico d={I.pen} /></button>
                  <button className="ib" title="Выше" aria-label="Выше" disabled={i === 0} onClick={() => act(api.moveProxy(p.id, true), setSt).catch(() => {})}><Ico d={I.up} /></button>
                  <button className="ib" title="Ниже" aria-label="Ниже" disabled={i === st.proxies.length - 1} onClick={() => act(api.moveProxy(p.id, false), setSt).catch(() => {})}><Ico d={I.down} /></button>
                  <button className="ib del" title="Удалить" aria-label="Удалить" onClick={async () => { if (await ask(`Удалить прокси «${p.name}»?`, { title: "AIRoute", kind: "warning" })) act(api.removeProxy(p.id), setSt).catch(() => {}); }}><Ico d={I.x} /></button>
                </div>
              </div>
            );
          })}
          <div className="row"><div className="grow"><div className="t">Переходить на запасной</div><div className="d">Если прокси не отвечает, AIRoute возьмёт следующий по списку и пришлёт уведомление</div></div>
            <Switch label="Переходить на запасной прокси" on={st.failover} onChange={(v) => { act(api.set("failover", v), setSt).catch(() => {}); }} /></div>
        </section>
      )}

      <h2 className="sec">Добавить прокси</h2>
      <form className="panel pad" onSubmit={(e) => { e.preventDefault(); if (draft.ok) add(); }}>
        <ProxyFields draft={draft} />
        <div className="addrow">
          <label className="field grow"><span>Название, если нужно</span><input className="input" value={name} onChange={(e) => setName(e.target.value)} placeholder="Например, Германия" /></label>
          <button className="btn primary" disabled={!draft.ok}>Добавить</button>
        </div>
      </form>
    </main>
  );
}

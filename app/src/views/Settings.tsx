import { useState } from "react";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import { errText, Seg3, Switch, toast } from "../ui";
import { act, type ViewProps } from "./common";

export default function Settings({ st, setSt }: ViewProps) {
  const [url, setUrl] = useState(st.updateUrl);
  const [upd, setUpd] = useState<string | null>(null);
  const [avail, setAvail] = useState(false);
  const [withPw, setWithPw] = useState(false);
  const set = (n: string, v: unknown) => act(api.set(n, v), setSt).catch(() => {});
  const checkUpd = async () => {
    setUpd("Проверяю…");
    try {
      if (url !== st.updateUrl) await act(api.set("updateUrl", url), setSt);
      const r = await api.checkUpdate();
      setAvail(r.available);
      setUpd(r.available ? `Есть версия ${r.version}` : "У тебя последняя версия");
    } catch (e) { setUpd(null); toast(errText(e), "err"); }
  };
  return (
    <div className="page">
      <div className="ph rise" style={{ ["--i" as string]: 0 }}><div><h1>Настройки</h1><p>AIRoute {st.version} · релей 127.0.0.1:{st.relayPort}</p></div></div>
      <div className="sgrid">
        <section className="tile rise" style={{ ["--i" as string]: 1 }}>
          <span className="eyebrow">Внешний вид и запуск</span>
          <div className="srow" style={{ marginTop: 6 }}><div className="grow"><div className="t">Тема</div><div className="d">Системная следует за Windows</div></div>
            <Seg3 value={st.theme} options={[["system", "Система"], ["light", "Светлая"], ["dark", "Тёмная"]]} onChange={(v) => set("theme", v)} /></div>
          <div className="srow"><div className="grow"><div className="t">Запускать вместе с Windows</div><div className="d">Стартует в трее без окна</div></div><Switch on={st.autostart} onChange={(v) => set("autostart", v)} /></div>
          <div className="srow"><div className="grow"><div className="t">Уведомления</div><div className="d">Прокси упал, ожил, сменилась страна</div></div><Switch on={st.notify} onChange={(v) => set("notify", v)} /></div>
        </section>
        <section className="tile rise" style={{ ["--i" as string]: 2 }}>
          <span className="eyebrow">Автопроверка прокси</span>
          <p className="hint" style={{ marginTop: 10 }}>Как часто проверять связь и страну IP. При сбое придёт уведомление, а если включены запасные прокси — AIRoute переключится сам.</p>
          <div style={{ marginTop: 14 }}><Seg3 value={st.autoCheckMin} options={[[0, "Выкл"], [5, "5 мин"], [10, "10 мин"], [30, "30 мин"], [60, "Час"]]} onChange={(v) => set("autoCheckMin", v)} /></div>
        </section>
        <section className="tile wide rise" style={{ ["--i" as string]: 3 }}>
          <div className="tile-head"><span className="eyebrow">Обновления</span>{upd && <span className={`chip ${avail ? "st-on" : ""}`}>{upd}</span>}</div>
          <p className="hint" style={{ marginTop: 8 }}>AIRoute сама проверяет новые версии на GitHub при запуске и раз в 6 часов. Обновления подписаны, чужие файлы программа не примет. Поле ниже нужно, только если хочешь брать обновления из другого места.</p>
          <div className="addrow"><input className="input mono" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="по умолчанию: релизы AIRoute на GitHub" spellCheck={false} />
            <button className="btn" onClick={checkUpd}>Проверить</button>
            {avail && <button className="btn primary" onClick={() => api.installUpdate().catch((e) => toast(errText(e), "err"))}>Установить</button>}</div>
        </section>
        <section className="tile rise" style={{ ["--i" as string]: 4 }}>
          <span className="eyebrow">Перенос настроек</span>
          <div style={{ display: "flex", gap: 8, marginTop: 14, flexWrap: "wrap" }}>
            <button className="btn" onClick={async () => { const p = await save({ defaultPath: "airoute-settings.json", filters: [{ name: "JSON", extensions: ["json"] }] }); if (p) api.exportSettings(p, withPw).then((m) => toast(m)).catch((e) => toast(errText(e), "err")); }}>Сохранить в файл</button>
            <button className="btn" onClick={async () => { const p = await open({ multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] }); if (typeof p === "string") act(api.importSettings(p), setSt).catch(() => {}); }}>Загрузить из файла</button>
          </div>
          <label className="check" style={{ marginTop: 12 }}><input type="checkbox" checked={withPw} onChange={(e) => setWithPw(e.target.checked)} />вместе с паролями</label>
          <p className="hint" style={{ marginTop: 8 }}>В программе пароли зашифрованы средствами Windows. В файл они попадут открытым текстом, только с этой галочкой.</p>
        </section>
        <section className="tile rise" style={{ ["--i" as string]: 5 }}>
          <span className="eyebrow">Обслуживание</span>
          <div style={{ display: "flex", flexDirection: "column", gap: 8, marginTop: 14 }}>
            <button className="btn danger" onClick={async () => { if (await ask("Выключить прокси для всех программ и вернуть прежние настройки Windows?", { title: "AIRoute", kind: "warning" })) act(api.turnOff(), setSt).catch(() => {}); }}>Выключить всё и вернуть как было</button>
            <div style={{ display: "flex", gap: 8 }}><button className="btn" style={{ flex: 1 }} onClick={() => api.openLog()}>Журнал</button><button className="btn" style={{ flex: 1 }} onClick={() => api.openDir()}>Папка настроек</button></div>
          </div>
        </section>
      </div>
    </div>
  );
}

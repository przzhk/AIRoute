import { useState } from "react";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import { errText, Seg, Switch, toast } from "../ui";
import { act, type ViewProps } from "./common";

const JSON_FILE = [{ name: "JSON", extensions: ["json"] }];

export default function Settings({ st, setSt, openSetup }: ViewProps & { openSetup: () => void }) {
  const [url, setUrl] = useState(st.updateUrl);
  const [upd, setUpd] = useState<string | null>(null);
  const [avail, setAvail] = useState(false);
  const [fallback, setFallback] = useState(false);
  const [busy, setBusy] = useState(false);
  const [withPw, setWithPw] = useState(false);
  const set = (n: string, v: unknown) => { act(api.set(n, v), setSt).catch(() => {}); };
  const checkUpd = async (address: string) => {
    setBusy(true); setUpd("Проверяю…"); setAvail(false); setFallback(false);
    try {
      if (address !== st.updateUrl) setSt((await api.setUpdateUrl(address)).state);
      setUrl(address);
      const r = await api.checkUpdate();
      setAvail(r.available); setFallback(r.fallback);
      setUpd(r.available ? `Есть версия ${r.version}` : "У вас последняя версия");
    } catch (e) { setUpd(null); toast(errText(e), "err"); }
    setBusy(false);
  };
  const exportFile = async () => {
    const p = await save({ defaultPath: "airoute-settings.json", filters: JSON_FILE });
    if (p) api.exportSettings(p, withPw).then((m) => toast(m)).catch((e) => toast(errText(e), "err"));
  };
  const importFile = async () => {
    const p = await open({ multiple: false, filters: JSON_FILE });
    if (typeof p === "string") act(api.importSettings(p), setSt).catch(() => {});
  };
  const turnOff = async () => {
    if (await ask("Выключить прокси для всех программ и вернуть прежние настройки Windows?", { title: "AIRoute", kind: "warning" })) act(api.turnOff(), setSt).catch(() => {});
  };

  return (
    <main className="page">
      <header className="ph"><div><h1>Настройки</h1><p>AIRoute {st.version}</p></div></header>

      <section className="panel rows">
        <div className="row"><div className="grow"><div className="t">Тема</div></div>
          <Seg label="Тема" value={st.theme} options={[["system", "Как в Windows"], ["light", "Светлая"], ["dark", "Тёмная"]]} onChange={(v) => set("theme", v)} /></div>
        <div className="row"><div className="grow"><div className="t">Запускать вместе с Windows</div><div className="d">Откроется в трее, без окна</div></div><Switch label="Запускать вместе с Windows" on={st.autostart} onChange={(v) => set("autostart", v)} /></div>
        <div className="row"><div className="grow"><div className="t">Уведомления</div><div className="d">Когда прокси пропал, вернулся или сменилась страна</div></div><Switch label="Уведомления" on={st.notify} onChange={(v) => set("notify", v)} /></div>
        <div className="row"><div className="grow"><div className="t">Автоматическая проверка прокси</div><div className="d">Проверяет связь и страну IP</div></div>
          <Seg label="Как часто проверять прокси" value={st.autoCheckMin} options={[[0, "Выкл"], [5, "5 мин"], [10, "10 мин"], [30, "30 мин"], [60, "Час"]]} onChange={(v) => set("autoCheckMin", v)} /></div>
        <div className="row"><div className="grow"><div className="t">Быстрая настройка</div><div className="d">Прокси, программы и включение по шагам</div></div><button className="btn" onClick={openSetup}>Пройти заново</button></div>
      </section>

      <h2 className="sec">Обновления</h2>
      <section className="panel rows">
        <div className="row"><div className="grow"><div className="t">{upd ?? "Новые версии"}</div><div className="d">{fallback ? "Ваш адрес обновлений не подошёл, поэтому проверили на GitHub" : "AIRoute сама ищет их на GitHub при запуске и раз в 6 часов. Файлы без подписи автора не установятся"}</div></div>
          {fallback && <button className="btn" disabled={busy} onClick={() => checkUpd("")}>Убрать адрес</button>}
          {avail && <button className="btn primary" onClick={() => api.installUpdate().catch((e) => toast(errText(e), "err"))}>Установить</button>}
          <button className="btn" disabled={busy} onClick={() => checkUpd(url.trim())}>Проверить</button></div>
        <details className="row more"><summary>Другой источник обновлений</summary>
          <input className="input mono" aria-label="Адрес обновлений" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="Пусто: релизы AIRoute на GitHub" spellCheck={false} /></details>
      </section>

      <h2 className="sec">Перенос на другой компьютер</h2>
      <section className="panel rows">
        <div className="row"><div className="grow"><div className="t">Файл настроек</div>
          <label className="check"><input type="checkbox" checked={withPw} onChange={(e) => setWithPw(e.target.checked)} />Сохранить вместе с паролями (в файле они будут открытым текстом)</label></div>
          <button className="btn" onClick={importFile}>Загрузить</button><button className="btn" onClick={exportFile}>Сохранить</button></div>
      </section>

      <h2 className="sec">Обслуживание</h2>
      <section className="panel rows">
        <div className="row"><div className="grow"><div className="t">Журнал и файлы программы</div><div className="d">Локальный адрес: <span className="mono">127.0.0.1:{st.relayPort}</span></div></div>
          <button className="btn" onClick={() => api.openLog()}>Журнал</button><button className="btn" onClick={() => api.openDir()}>Папка настроек</button></div>
        <div className="row"><div className="grow"><div className="t">Вернуть Windows как было</div><div className="d">Отключит прокси у всех программ и восстановит прежние настройки</div></div><button className="btn danger" onClick={turnOff}>Выключить всё</button></div>
      </section>
    </main>
  );
}

import { useState } from "react";
import { api } from "../api";
import { refreshApps, useAppIcons, useInstalled } from "../icons";
import { AppIcon, errText, I, Ico, Switch, toast } from "../ui";
import { act, appStatus, isInstalled, isRouted, ROUTE, type ViewProps } from "./common";

export default function Apps({ st, setSt }: ViewProps) {
  const icons = useAppIcons();
  const installed = useInstalled();
  const [busy, setBusy] = useState<string | null>(null);
  const run = async (id: string, running: boolean) => {
    setBusy(id);
    try { toast(running ? await api.restartApp(id) : await api.launchApp(id)); setTimeout(refreshApps, 5000); }
    catch (e) { toast(errText(e), "err"); }
    setBusy(null);
  };
  const set = (n: string) => (v: boolean) => { act(api.set(n, v), setSt).catch(() => {}); };

  return (
    <main className="page">
      <header className="ph">
        <div><h1>Программы</h1><p>Выберите, что пускать через прокси. Если программа уже открыта, перезапустите её после изменения.</p></div>
        <button className="btn" onClick={() => refreshApps().then(() => toast("Список программ обновлён"))}><Ico d={I.refresh} />Обновить</button>
      </header>
      <section className="panel rows">
        {st.apps.map((a) => {
          const [cls, label] = appStatus(a, installed);
          const here = isInstalled(a, installed);
          return (
            <div key={a.id} className={`row app ${here ? "" : "idle"}`}>
              <AppIcon id={a.id} icon={icons[a.id]} size={44} />
              <div className="grow"><div className="t">{a.name}</div><div className="d"><span className={`st ${cls}`}>{label}</span>{a.id === "chatgpt" && ", Codex внутри этой программы"}</div></div>
              {here && <button className="btn" disabled={busy === a.id} onClick={() => run(a.id, a.running)}>{busy === a.id && <span className="spin" />}{a.running ? "Перезапустить" : "Запустить"}</button>}
              <Switch label={`${a.name} через прокси`} on={isRouted(st, ROUTE[a.id])} onChange={set(ROUTE[a.id])} />
            </div>
          );
        })}
      </section>

      <h2 className="sec">Способы подключения</h2>
      <section className="panel rows">
        <div className="row"><div className="grow"><div className="t">Автонастройка прокси Windows</div><div className="d">Основной способ. Программы и браузеры подхватывают её сами</div></div>
          <Switch label="Автонастройка прокси Windows" on={st.on} onChange={set("systemPAC")} /></div>
        <div className="row"><div className="grow"><div className="t">Claude Code в терминале</div><div className="d">Прокси запишется в <code>.claude\settings.json</code>, прежний файл сохранится</div></div>
          <Switch label="Claude Code в терминале" on={st.claudeCode} onChange={set("claudeCode")} /></div>
        <div className="row"><div className="grow"><div className="t">Codex CLI в терминале</div><div className="d">{st.codexCLI && st.codexInstalled === false ? <span className="warn">Codex CLI не установлен: <code>npm i -g @openai/codex</code></span> : <>Команда <code>codex</code> пойдёт через прокси. После включения откройте терминал заново</>}</div></div>
          <Switch label="Codex CLI в терминале" on={st.codexCLI} onChange={set("codexCLI")} /></div>
        <div className="row"><div className="grow"><div className="t">Настройки Antigravity</div><div className="d">{st.antigravityInstalled || st.antigravity ? <>Прокси запишется в <code>http.proxy</code>: он нужен для входа и агента</> : "Antigravity не найден на этом компьютере"}</div></div>
          <Switch label="Настройки Antigravity" on={st.antigravity} disabled={!st.antigravityInstalled && !st.antigravity} onChange={set("antigravity")} /></div>
        <div className="row"><div className="grow"><div className="t">Переменные HTTP_PROXY и HTTPS_PROXY</div><div className="d">Для программ, которые не читают автонастройку. Весь их трафик пойдёт через прокси</div></div>
          <Switch label="Переменные HTTP_PROXY и HTTPS_PROXY" on={st.envVars} onChange={set("envVars")} /></div>
      </section>
    </main>
  );
}

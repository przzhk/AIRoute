import { useState } from "react";
import { api } from "../api";
import { loadIcons, useAppIcons } from "../icons";
import { AppIcon, APP_GLOW, errText, I, Ico, Switch, toast } from "../ui";
import { act, type ViewProps } from "./common";

const GROUP: Record<string, string> = { claude: "group:claude", chatgpt: "group:openai", antigravity: "group:antigravity", cursor: "preset:cursor" };

export default function Apps({ st, setSt }: ViewProps) {
  const icons = useAppIcons();
  const [busy, setBusy] = useState<string | null>(null);
  const routedSetting = (id: string) => {
    const g = GROUP[id];
    return g.startsWith("preset:") ? !!st.presetsOn[g.slice(7)] : !!st.groupsOn[g.slice(6)];
  };
  const run = async (id: string, running: boolean) => {
    setBusy(id);
    try { toast(running ? await api.restartApp(id) : await api.launchApp(id)); setTimeout(() => loadIcons(true), 5000); }
    catch (e) { toast(errText(e), "err"); }
    setBusy(null);
  };
  const set = (n: string) => (v: boolean) => act(api.set(n, v), setSt).catch(() => {});
  const onCount = st.apps.filter((a) => a.running && a.routed).length;

  return (
    <div className="page">
      <div className="ph rise" style={{ ["--i" as string]: 0 }}>
        <div><h1>Программы</h1><p>{st.on ? <><b>{onCount} из {st.apps.length}</b> идут через прокси</> : "Прокси выключен — все программы идут напрямую"}</p></div>
        <button className="btn" onClick={() => loadIcons(true).then(() => toast("Значки обновлены"))}><Ico d={I.refresh} className="ic" />Обновить</button>
      </div>
      <div className="callout rise" style={{ ["--i" as string]: 1 }}><Ico d={I.info} />Уже открытые программы начнут ходить через прокси только после перезапуска. Нажми «Перезапустить» у нужной.</div>
      <div className="cards" style={{ gridTemplateColumns: `repeat(${st.apps.length}, 1fr)` }}>
        {st.apps.map((a, i) => {
          const via = routedSetting(a.id);
          const s = !a.running ? ["st-idle", "не запущена"] : a.routed ? ["st-on", "через прокси"] : ["st-direct", "напрямую"];
          return (
            <section key={a.id} className={`tile card rise ${a.running ? "" : "idle"}`} style={{ ["--i" as string]: i + 2, ["--app" as string]: APP_GLOW[a.id] }}>
              <div className="backlight" />
              <AppIcon id={a.id} name={a.name} icon={icons[a.id]} size={64} />
              <div className="nm">{a.name}</div>
              <span className={`chip ${s[0]}`}><span className="dot" />{s[1]}</span>
              {a.id === "chatgpt" && <span className="linkbadge" title="С июля 2026 Codex живёт внутри приложения ChatGPT"><Ico d={I.term} />Codex внутри</span>}
              <div className={`seg ${via ? "" : "right"}`}>
                <span className="thumb" />
                <button className={via ? "on" : ""} onClick={() => !via && act(api.set(GROUP[a.id], true), setSt).catch(() => {})}>Прокси</button>
                <button className={via ? "" : "on"} onClick={() => via && act(api.set(GROUP[a.id], false), setSt).catch(() => {})}>Напрямую</button>
              </div>
              <button className="btn" disabled={busy === a.id} onClick={() => run(a.id, a.running)}>
                {busy === a.id ? <span className="spin" /> : a.running ? <><Ico d={I.restart} className="ic" />Перезапустить</> : <><Ico d={I.play} />Запустить</>}
              </button>
            </section>
          );
        })}
      </div>
      <div className="sec rise" style={{ ["--i" as string]: 7 }}><h2>Как подключать</h2><span>Можно включить несколько способов сразу</span></div>
      <div className="opts">
        <div className="tile opt main rise" style={{ ["--i" as string]: 8 }}>
          <span className="oi"><Ico d={I.win} /></span>
          <div><div className="t">Автонастройка прокси Windows <span className="badge">главный</span></div><div className="d">Программы и браузеры берут её сами</div></div>
          <Switch on={st.systemPAC} onChange={set("systemPAC")} />
        </div>
        <div className="tile opt rise" style={{ ["--i" as string]: 9 }}>
          <span className="oi"><Ico d={I.term} /></span>
          <div><div className="t">Claude Code в терминале</div><div className="d">Пишет прокси в <code>.claude\settings.json</code>, с копией</div></div>
          <Switch on={st.claudeCode} onChange={set("claudeCode")} />
        </div>
        <div className="tile opt rise" style={{ ["--i" as string]: 10 }}>
          <span className="oi"><Ico d={I.term} /></span>
          <div><div className="t">Codex CLI в терминале</div><div className="d">Обёртка <code>codex</code> подставит прокси. Открой терминал заново{st.codexCLI && st.codexInstalled === false && <span className="warnline">Codex CLI не установлен: npm i -g @openai/codex</span>}</div></div>
          <Switch on={st.codexCLI} onChange={set("codexCLI")} />
        </div>
        <div className="tile opt rise" style={{ ["--i" as string]: 11 }}>
          <span className="oi"><Ico d={I.pen} /></span>
          <div><div className="t">Antigravity: настройки редактора</div><div className="d">{st.antigravityInstalled || st.antigravity ? <>Пишет <code>http.proxy</code> для входа и агента</> : "Antigravity не найден на этом компьютере"}</div></div>
          <Switch on={st.antigravity} disabled={!st.antigravityInstalled && !st.antigravity} onChange={set("antigravity")} />
        </div>
        <div className="tile opt rise" style={{ ["--i" as string]: 12, gridColumn: "span 2" }}>
          <span className="oi"><Ico d={I.env} /></span>
          <div><div className="t">Переменные HTTP(S)_PROXY для всех программ</div><div className="d">Для программ, которые не читают автонастройку. Весь их трафик пойдёт через прокси</div></div>
          <Switch on={st.envVars} onChange={set("envVars")} />
        </div>
      </div>
    </div>
  );
}

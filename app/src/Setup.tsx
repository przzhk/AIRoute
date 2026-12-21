import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { api, type CheckItem } from "./api";
import { useAppIcons, useInstalled } from "./icons";
import { PowerSwitch } from "./PowerSwitch";
import { ProxyFields, useProxyDraft } from "./ProxyFields";
import { AppIcon, countryName, errText, I, Ico, Seg, Switch, toast } from "./ui";
import { act, isInstalled, isRouted, listText, ROUTE, type ViewProps } from "./views/common";
import { CheckList } from "./views/Home";

const STEPS = ["Прокси", "Программы", "Настройки", "Включение"];
const EASE = [0.23, 1, 0.32, 1] as const;

function Screen({ title, text, children, actions, onSubmit, back }: { title: string; text: string; children: ReactNode; actions: ReactNode; onSubmit: () => void; back?: () => void }) {
  return (
    <form className="setup-screen" onSubmit={(e: FormEvent) => { e.preventDefault(); onSubmit(); }}>
      <div className="setup-body"><h1 tabIndex={-1}>{title}</h1><p className="lead">{text}</p>{children}</div>
      <div className="setup-actions">{back && <button type="button" className="btn back" onClick={back}>Назад</button>}{actions}</div>
    </form>
  );
}

/** Причина отказа для человека: с заглавной буквы и без служебного кода Windows. */
const reason = (e: string) => {
  const t = e.replace(/\s*\(os error \d+\)/g, "").trim().replace(/\.*$/, ".");
  return t.charAt(0).toUpperCase() + t.slice(1);
};

function ProxyStep({ st, setSt, next }: ViewProps & { next: () => void }) {
  const draft = useProxyDraft();
  const [adding, setAdding] = useState(!st.proxies.length);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Прокси, добавленный на этом шаге: повторная попытка исправляет его, а не создаёт второй.
  const mine = useRef<string | null>(null);
  useEffect(() => setError(null), [draft.raw]);
  const active = st.proxies.find((p) => p.active);

  const submit = async () => {
    if (busy || (adding && !draft.ok)) return;
    setBusy(true);
    setError(null);
    try {
      let id = active?.id;
      if (adding) {
        const old = new Set(st.proxies.map((p) => p.id));
        const known = mine.current && old.has(mine.current) ? mine.current : null;
        const r = known ? await api.updateProxy(known, draft.raw, "") : await api.addProxy(draft.raw, "");
        id = known ?? r.state.proxies.find((p) => !old.has(p.id))?.id;
        mine.current = id ?? null;
        setSt(r.state);
        if (id && r.state.active !== id) setSt((await api.setActive(id)).state);
      }
      if (id) await api.ping(id);
      next();
    } catch (e) { setError(errText(e)); }
    setBusy(false);
  };

  return (
    <Screen title={adding ? "Вставьте данные прокси" : "Через какой прокси идти"} onSubmit={submit}
      text={adding ? "Скопируйте их из письма или личного кабинета сервиса, где вы взяли прокси. Можно вставить строку целиком." : "Выберите один из сохранённых или добавьте новый."}
      actions={<>
        {error && <button type="button" className="btn" onClick={next}>Продолжить без проверки</button>}
        <button className="btn primary" disabled={busy || (adding && !draft.ok)}>{busy ? <><span className="spin" />Проверяю связь</> : error ? "Проверить ещё раз" : "Проверить и продолжить"}</button>
      </>}>
      {adding ? <ProxyFields draft={draft} autoFocus /> : (
        <div className="panel rows">
          {st.proxies.map((p) => (
            <label key={p.id} className="row pick"><input type="radio" name="proxy" checked={p.active} onChange={() => { setError(null); act(api.setActive(p.id), setSt).catch(() => {}); }} />
              <span className="grow"><span className="t">{p.name}</span><span className="d mono clip">{p.display}</span></span></label>
          ))}
        </div>
      )}
      {st.proxies.length > 0 && !mine.current && <button type="button" className="link" onClick={() => { setError(null); setAdding(!adding); }}>{adding ? "Выбрать из сохранённых" : "Добавить другой прокси"}</button>}
      {error && <div className="callout" role="alert"><Ico d={I.alert} /><span><b>Прокси не отвечает.</b> {reason(error)} Проверьте адрес, логин и пароль.</span></div>}
    </Screen>
  );
}

function AppsStep({ st, setSt, next, back }: ViewProps & { next: () => void; back: () => void }) {
  const icons = useAppIcons();
  const installed = useInstalled();
  const known = Object.keys(installed).length > 0;
  const [touched, setTouched] = useState<Record<string, boolean>>({});
  const [busy, setBusy] = useState(false);
  // При первой настройке отмечаем то, что есть на компьютере. Дальше показываем сохранённый выбор.
  const suggest = !st.setupDone && known && st.apps.some((a) => isInstalled(a, installed));
  const options = [
    ...st.apps.map((a) => ({ key: ROUTE[a.id], on: suggest ? isInstalled(a, installed) : isRouted(st, ROUTE[a.id]) })),
    ...[...st.groups.filter((g) => g.id === "other").map((g) => `group:${g.id}`), ...st.presets.filter((p) => p.id !== "cursor").map((p) => `preset:${p.id}`)].map((key) => ({ key, on: isRouted(st, key) })),
  ].map((o) => ({ ...o, on: touched[o.key] ?? o.on }));
  const on = Object.fromEntries(options.map((o) => [o.key, o.on]));
  const flip = (key: string) => setTouched((t) => ({ ...t, [key]: !on[key] }));
  const any = options.some((o) => o.on);
  const services = [...st.groups.filter((g) => g.id === "other").map((g) => ({ ...g, key: `group:${g.id}` })), ...st.presets.filter((p) => p.id !== "cursor").map((p) => ({ ...p, key: `preset:${p.id}` }))];

  const submit = async () => {
    if (busy || !any) return;
    setBusy(true);
    try {
      for (const o of options) if (o.on !== isRouted(st, o.key)) setSt((await api.set(o.key, o.on)).state);
      next();
    } catch (e) { toast(errText(e), "err"); }
    setBusy(false);
  };

  return (
    <Screen title="Что пустить через прокси" text="Отмеченные программы и их сайты в браузере пойдут через прокси. Всё остальное не изменится." onSubmit={submit} back={back}
      actions={<>{!any && <span className="hint">Отметьте хотя бы одну программу</span>}<button className="btn primary" disabled={busy || !any}>{busy && <span className="spin" />}Продолжить</button></>}>
      <div className="panel rows">
        {st.apps.map((a) => (
          <label key={a.id} className="row pick">
            <AppIcon id={a.id} icon={icons[a.id]} size={36} />
            <span className="grow"><span className="t">{a.name}</span>{known && <span className="d">{isInstalled(a, installed) ? "Есть на этом компьютере" : "Не установлена. Можно отметить заранее"}</span>}</span>
            <input type="checkbox" checked={on[ROUTE[a.id]]} onChange={() => flip(ROUTE[a.id])} />
          </label>
        ))}
      </div>
      <h2 className="sec">Ещё сервисы</h2>
      <div className="chips">
        {services.map((p) => <button type="button" key={p.key} className="pchip" aria-pressed={on[p.key]} title={p.domains.join(", ")} onClick={() => flip(p.key)}><AppIcon id={p.id} size={20} />{p.name}</button>)}
      </div>
    </Screen>
  );
}

function PrefsStep({ st, setSt, next, back }: ViewProps & { next: () => void; back: () => void }) {
  const set = (n: string, v: unknown) => { act(api.set(n, v), setSt).catch(() => {}); };
  return (
    <Screen title="Как AIRoute будет работать" text="Всё это можно поменять позже в настройках." onSubmit={next} back={back} actions={<button className="btn primary">Продолжить</button>}>
      <div className="panel rows">
        <div className="row"><div className="grow"><div className="t">Запускать вместе с Windows</div><div className="d">Откроется в трее, без окна</div></div><Switch label="Запускать вместе с Windows" on={st.autostart} onChange={(v) => set("autostart", v)} /></div>
        <div className="row"><div className="grow"><div className="t">Уведомления</div><div className="d">Когда прокси пропал, вернулся или сменилась страна</div></div><Switch label="Уведомления" on={st.notify} onChange={(v) => set("notify", v)} /></div>
        <div className="row"><div className="grow"><div className="t">Тема</div></div><Seg label="Тема" value={st.theme} options={[["system", "Как в Windows"], ["light", "Светлая"], ["dark", "Тёмная"]]} onChange={(v) => set("theme", v)} /></div>
      </div>
    </Screen>
  );
}

function PowerStep({ st, setSt, back, fix, done }: ViewProps & { back: () => void; fix: () => void; done: () => void }) {
  const icons = useAppIcons();
  const [checks, setChecks] = useState<CheckItem[] | null>(null);
  const [checking, setChecking] = useState(false);
  const [restarted, setRestarted] = useState<Record<string, "busy" | "done">>({});
  const chosen = st.apps.filter((a) => isRouted(st, ROUTE[a.id]));
  const reopen = chosen.filter((a) => a.running);
  const broken = checks?.some((c) => (c.id === "conn" || c.id === "country") && c.status === "fail");

  const failed = checks?.some((c) => c.status === "fail");
  const problem = failed || checks?.some((c) => c.status !== "ok");

  const country = checks?.find((c) => c.id === "country" && c.status === "ok")?.text.slice(0, 2);

  const check = async () => {
    setChecking(true);
    setChecks(null);
    try { setChecks(await api.checks()); } catch (e) { toast(errText(e), "err"); }
    setChecking(false);
  };
  const toggle = async () => {
    const r = await act(api.set("togglePower", null), setSt).catch(() => null);
    if (r?.state.on) check(); else setChecks(null);
  };
  useEffect(() => { if (st.on) check(); }, []);
  const restart = async (id: string) => {
    setRestarted((x) => ({ ...x, [id]: "busy" }));
    try { toast(await api.restartApp(id)); setRestarted((x) => ({ ...x, [id]: "done" })); }
    catch (e) { toast(errText(e), "err"); setRestarted(({ [id]: _, ...x }) => x); }
  };

  const title = !st.on ? "Осталось включить" : checking ? "Проверяю, что всё открывается" : broken ? "Прокси включён, но есть проблема" : "Готово, AIRoute работает";
  const who = chosen.length ? listText(chosen.map((a) => a.name)) : "Выбранные сервисы";
  return (
    <Screen title={title} onSubmit={done} back={back} text={!st.on ? "Нажмите на переключатель. Выключить прокси можно в любой момент, прежние настройки Windows вернутся." : `Через прокси: ${who}.`}
      actions={<>{broken && <button type="button" className="btn" onClick={fix}>Изменить прокси</button>}<button className={`btn ${st.on ? "primary" : ""}`}>{st.on ? "Открыть AIRoute" : "Закончить без включения"}</button></>}>
      <div className="setup-power"><PowerSwitch on={st.on} onToggle={toggle} height={80} /></div>
      {st.on && checking && <p className="hint wait" role="status"><span className="spin" />Обычно это занимает до 20 секунд</p>}
      {st.on && checks && (
        <details className="panel setup-checks" open={checks.some((c) => c.status !== "ok")}>
          <summary><Ico d={problem ? I.alert : I.check} className={failed ? "bad" : problem ? "warn" : "good"} />{failed ? "Проверка нашла проблему" : problem ? "Работает, но есть замечания" : `Проверка пройдена${country ? `, страна: ${countryName(country)}` : ""}`}<span className="more">Подробнее</span></summary>
          <CheckList items={checks} />
        </details>
      )}
      {st.on && checks && !broken && reopen.length > 0 && <>
        <h2 className="sec">Перезапустите открытые программы</h2>
        <p className="hint under">Они пойдут через прокси только после перезапуска. Сначала сохраните в них работу.</p>
        <div className="panel rows">
          {reopen.map((a) => (
            <div key={a.id} className="row"><AppIcon id={a.id} icon={icons[a.id]} size={32} /><div className="grow"><div className="t">{a.name}</div>{restarted[a.id] === "done" && <div className="d">Перезапущена</div>}</div>
              {restarted[a.id] === "done" ? <Ico d={I.check} className="good" /> : <button type="button" className="btn" disabled={restarted[a.id] === "busy"} onClick={() => restart(a.id)}>{restarted[a.id] === "busy" && <span className="spin" />}Перезапустить</button>}</div>
          ))}
        </div>
      </>}
    </Screen>
  );
}

/** Мастер первой настройки. Открывается сам, пока нет прокси, и снова из настроек. */
export default function Setup({ st, setSt, onClose }: ViewProps & { onClose: () => void }) {
  const [[step, dir], setStep] = useState<[number, number]>([0, 1]);
  const box = useRef<HTMLDivElement>(null);
  const still = useReducedMotion();
  // Загружаем заранее, чтобы галочки на втором шаге не менялись на глазах.
  useAppIcons();
  useInstalled();
  const go = (n: number) => setStep(([s]) => [n, n > s ? 1 : -1]);
  const next = () => go(step + 1);
  const back = () => go(step - 1);
  const finished = step === STEPS.length - 1 && st.on;
  const mounted = useRef(false);
  useEffect(() => {
    if (!mounted.current) { mounted.current = true; return; }
    box.current?.querySelector<HTMLElement>(`[data-step="${step}"] h1`)?.focus({ preventScroll: true });
  }, [step]);
  const shift = still ? 0 : 28;
  const p = { st, setSt, next, back };

  return (
    <div className="setup">
      <aside>
        <ol>
          <span className="track" aria-hidden="true"><i style={{ transform: `scaleY(${step / (STEPS.length - 1)})` }} /></span>
          {STEPS.map((name, i) => (
            <li key={name} className={`${i < step || finished ? "past" : ""} ${i === step ? "now" : ""}`} aria-current={i === step ? "step" : undefined}>
              <button type="button" disabled={i >= step} onClick={() => go(i)}><span className="node" />{name}</button>
            </li>
          ))}
        </ol>
        {step < STEPS.length - 1 && <button type="button" className="link quiet" onClick={onClose}>{st.setupDone ? "Закрыть настройку" : "Пропустить настройку"}</button>}
      </aside>
      <div className="setup-stage" ref={box}>
        <AnimatePresence mode="popLayout" initial={false} custom={dir}>
          <motion.div key={step} data-step={step} className="setup-slide" custom={dir}
            variants={{
              from: (d: number) => ({ opacity: 0, x: d * shift }),
              here: { opacity: 1, x: 0, transition: { duration: 0.3, ease: EASE } },
              gone: (d: number) => ({ opacity: 0, x: d * -shift, transition: { duration: 0.16, ease: EASE } }),
            }} initial="from" animate="here" exit="gone">
            {step === 0 ? <ProxyStep {...p} /> : step === 1 ? <AppsStep {...p} /> : step === 2 ? <PrefsStep {...p} /> : <PowerStep st={st} setSt={setSt} back={back} fix={() => go(0)} done={onClose} />}
          </motion.div>
        </AnimatePresence>
      </div>
    </div>
  );
}

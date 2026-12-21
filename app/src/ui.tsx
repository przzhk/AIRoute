import { AnimatePresence, motion } from "motion/react";
import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import * as Flags from "country-flag-icons/react/3x2";
import { BUNDLED } from "./icons";

export const errText = (e: unknown) => (typeof e === "string" ? e : (e as Error)?.message ?? String(e));

export function Switch({ on, onChange, disabled, label }: { on: boolean; onChange: (v: boolean) => void; disabled?: boolean; label: string }) {
  return <button type="button" role="switch" className="sw" aria-label={label} aria-checked={on} disabled={disabled} onClick={() => onChange(!on)} />;
}

/** Выбор одного из нескольких значений. */
export function Seg<T extends string | number>({ value, options, onChange, label }: { value: T; options: [T, string][]; onChange: (v: T) => void; label: string }) {
  return (
    <div className="seg" role="group" aria-label={label}>
      {options.map(([v, l]) => (
        <button type="button" key={String(v)} aria-pressed={v === value} onClick={() => v !== value && onChange(v)}>{l}</button>
      ))}
    </div>
  );
}

export const fmtNum = (v: number, dec = 0) => new Intl.NumberFormat("ru-RU", { minimumFractionDigits: dec, maximumFractionDigits: dec }).format(v);

export const countryName = (code: string) => {
  try { return code ? new Intl.DisplayNames(["ru"], { type: "region" }).of(code.toUpperCase()) ?? code : ""; } catch { return code; }
};

export function Flag({ code, size = 40 }: { code: string; size?: number }) {
  const F = (Flags as Record<string, (p: { title?: string }) => ReactNode>)[code?.toUpperCase()] as ((p: { title?: string }) => ReactNode) | undefined;
  return <span className={`flag ${F ? "" : "none"}`} style={{ width: size, height: size }}>{F ? <F title={countryName(code)} /> : <Ico d={I.proxy} />}</span>;
}

/** Значок программы: настоящий из её exe, а если программы на компьютере нет, то встроенный логотип. */
export function AppIcon({ id, icon, size = 40 }: { id: string; icon?: string; size?: number }) {
  const src = icon ?? BUNDLED[id];
  return (
    <span className={`app-ico ${icon ? "" : src ? "plate" : "none"}`} style={{ width: size, height: size }}>
      {src ? <img src={src} alt="" draggable={false} /> : <Ico d={I.apps} />}
    </span>
  );
}

// ---------- тосты ----------
type ToastT = { id: number; text: string; kind: "ok" | "err" };
let push: (t: Omit<ToastT, "id">) => void = () => {};
export const toast = (text: string | string[], kind: "ok" | "err" = "ok") =>
  (Array.isArray(text) ? text : [text]).filter(Boolean).forEach((t) => push({ text: t, kind }));
export function Toasts() {
  const [list, setList] = useState<ToastT[]>([]);
  useEffect(() => {
    let n = 0;
    push = (t) => {
      const id = ++n;
      setList((l) => [...l.slice(-2), { ...t, id }]);
      setTimeout(() => setList((l) => l.filter((x) => x.id !== id)), t.kind === "err" ? 8000 : 4500);
    };
  }, []);
  return (
    <div className="toasts" role="status">
      <AnimatePresence mode="popLayout">
        {list.map((t) => (
          <motion.button type="button" key={t.id} className={`toast ${t.kind}`} layout="position" title="Скрыть"
            initial={{ opacity: 0, y: 16 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: 8, transition: { duration: 0.15 } }}
            transition={{ duration: 0.3, ease: [0.23, 1, 0.32, 1] }}
            onClick={() => setList((l) => l.filter((x) => x.id !== t.id))}>
            <Ico d={t.kind === "err" ? I.alert : I.check} /><span>{t.text}</span>
          </motion.button>
        ))}
      </AnimatePresence>
    </div>
  );
}

/** Окно поверх программы. Esc, возврат фокуса и блокировку фона даёт сам <dialog>. */
export function Sheet({ open, onClose, title, children }: { open: boolean; onClose: () => void; title: string; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    if (open && !ref.current?.open) ref.current?.showModal();
    if (!open && ref.current?.open) ref.current.close();
  }, [open]);
  return (
    <dialog ref={ref} className="sheet" aria-labelledby={id} onClose={onClose} onClick={(e) => e.target === ref.current && onClose()}>
      <div className="sheet-in"><h2 id={id}>{title}</h2>{children}</div>
    </dialog>
  );
}

/** График задержки за 10 минут: линия и отмеченные промежутки без связи. */
export function LatencyChart({ points }: { points: [number, number | null][] }) {
  const ref = useRef<SVGSVGElement>(null);
  const [{ w: W, h: H }, setSize] = useState({ w: 0, h: 0 });
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(() => { const r = el.getBoundingClientRect(); setSize({ w: r.width, h: r.height }); });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const N = 120;
  const data: (number | null | undefined)[] = Array(Math.max(0, N - points.length)).fill(undefined).concat(points.map((p) => p[1]));
  const vals = data.filter((v): v is number => v != null);
  const YMAX = Math.max(300, Math.ceil((Math.max(0, ...vals) * 1.15) / 100) * 100);
  const L = 32, B = 20, T = 6, cw = Math.max(1, W - L - 4), ch = Math.max(1, H - B - T), dx = cw / (N - 1), y = (v: number) => T + ch - (v / YMAX) * ch;
  const segs: [number, number][][] = [];
  const gaps: [number, number][] = [];
  let cur: [number, number][] = [];
  data.forEach((v, i) => {
    if (v != null) { cur.push([L + i * dx, y(v)]); return; }
    if (cur.length) segs.push(cur);
    cur = [];
    if (v === null) { const g = gaps[gaps.length - 1]; if (g && g[1] === i) g[1] = i + 1; else gaps.push([Math.max(0, i - 1), i + 1]); }
  });
  if (cur.length) segs.push(cur);
  const last = data[N - 1] != null ? segs[segs.length - 1]?.slice(-1)[0] : null;
  const ticks = [0, Math.round(YMAX / 200) * 100];
  return (
    <svg className="plot" ref={ref} role="img" aria-label={vals.length ? `Задержка за 10 минут, от ${Math.min(...vals)} до ${Math.max(...vals)} мс` : "Данных о задержке пока нет"}>
      {W > 0 && <>
        {ticks.map((v) => <g key={v}><line className="grid" x1={L} x2={W} y1={y(v)} y2={y(v)} /><text className="axis" x={L - 8} y={y(v) + 4} textAnchor="end">{v}</text></g>)}
        {["10 мин назад", "5 мин", "сейчас"].map((t, i) => <text key={t} className="axis" x={i === 0 ? L : i === 1 ? L + cw / 2 : W - 2} y={H - 4} textAnchor={i === 0 ? "start" : i === 1 ? "middle" : "end"}>{t}</text>)}
        {gaps.map(([a, b]) => <rect className="gap" key={a} x={L + a * dx} y={T} width={(Math.min(b, N - 1) - a) * dx} height={ch} />)}
        {segs.map((s, i) => <polyline key={i} className="line" points={s.map((p) => p.join(",")).join(" ")} />)}
        {last && <circle className="head" cx={last[0]} cy={last[1]} r="3.5" />}
        {!segs.length && <text className="axis" x={L + cw / 2} y={T + ch / 2} textAnchor="middle">Первые замеры появятся через несколько секунд</text>}
      </>}
    </svg>
  );
}

export const quality = (ms: number | null | undefined): [string, string] =>
  ms === undefined ? ["st-idle", "измеряю"] : ms === null ? ["st-fail", "нет связи"] : ms < 250 ? ["st-on", "отлично"] : ms < 600 ? ["st-idle", "нормально"] : ["st-direct", "медленно"];

export const I = {
  home: <path d="M4 10.5 12 4l8 6.5V19a1 1 0 0 1-1 1h-4.5v-5h-5v5H5a1 1 0 0 1-1-1z" />,
  proxy: <><circle cx="12" cy="12" r="8.5" /><path d="M3.5 12h17M12 3.5c2.4 2.3 3.6 5.1 3.6 8.5s-1.2 6.2-3.6 8.5c-2.4-2.3-3.6-5.1-3.6-8.5S9.6 5.8 12 3.5z" /></>,
  apps: <><rect x="4" y="4" width="6.5" height="6.5" rx="1.5" /><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.5" /><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.5" /><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.5" /></>,
  traffic: <><path d="M8 4v16M8 4 4.5 7.5M8 4l3.5 3.5M16 20V4M16 20l-3.5-3.5M16 20l3.5-3.5" /></>,
  settings: <><path d="M4 7h9M17 7h3M4 17h3M11 17h9" /><circle cx="15" cy="7" r="2" /><circle cx="9" cy="17" r="2" /></>,
  gauge: <><path d="M4.5 16a8 8 0 1 1 15 0" /><path d="m12 13 3.5-4" /></>,
  restart: <><path d="M20 11a8 8 0 1 0-2.3 5.7" /><path d="M20 5v6h-6" /></>,
  refresh: <path d="M20 11a8 8 0 0 0-14.7-4.3M4 5v4h4M4 13a8 8 0 0 0 14.7 4.3M20 19v-4h-4" />,
  up: <path d="m6 15 6-6 6 6" />, down: <path d="m6 9 6 6 6-6" />, x: <path d="m6 6 12 12M18 6 6 18" />,
  plus: <path d="M12 5v14M5 12h14" />,
  pen: <><path d="M14.5 4.5 19.5 9.5 9 20H4v-5z" /><path d="m12 7 5 5" /></>,
  info: <><circle cx="12" cy="12" r="9" /><path d="M12 11v5M12 8h.01" /></>,
  alert: <><path d="M12 4 21 19.5H3z" /><path d="M12 10v4M12 16.8h.01" /></>,
  check: <path d="m5 12.5 4.5 4.5L19 7.5" />,
};
export const Ico = ({ d, className }: { d: ReactNode; className?: string }) => <svg viewBox="0 0 24 24" className={`ico ${className ?? ""}`} aria-hidden="true">{d}</svg>;

import { AnimatePresence, motion } from "motion/react";
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import * as Flags from "country-flag-icons/react/3x2";

export const errText = (e: unknown) => (typeof e === "string" ? e : (e as Error)?.message ?? String(e));

/** Живое «северное сияние» на фоне; при выключении обесцвечивается (класс .off на корне). */
export function Sky() {
  return (
    <div className="sky" aria-hidden>
      <div className="blob b1" /><div className="blob b2" /><div className="blob b3" /><div className="blob b4" />
      <div className="ribbon" /><div className="vignette" /><div className="grain" />
    </div>
  );
}

/** «Прожектор» за курсором на всех плитках. */
export function useSpotlight() {
  useEffect(() => {
    const f = (e: PointerEvent) => {
      const t = (e.target as HTMLElement)?.closest?.(".tile") as HTMLElement | null;
      if (!t) return;
      const r = t.getBoundingClientRect();
      t.style.setProperty("--mx", `${e.clientX - r.left}px`);
      t.style.setProperty("--my", `${e.clientY - r.top}px`);
    };
    document.addEventListener("pointermove", f);
    return () => document.removeEventListener("pointermove", f);
  }, []);
}

export function Switch({ on, onChange, disabled, label }: { on: boolean; onChange: (v: boolean) => void; disabled?: boolean; label?: string }) {
  return <button className={`sw ${on ? "on" : ""}`} aria-label={label} aria-pressed={on} disabled={disabled} style={disabled ? { opacity: 0.4 } : undefined} onClick={() => !disabled && onChange(!on)} />;
}

/** Сегменты с ползунком-лаймом, который перетекает пружиной. */
export function Seg3<T extends string | number>({ value, options, onChange }: { value: T; options: [T, string][]; onChange: (v: T) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: 3, width: 0 });
  useLayoutEffect(() => {
    const el = box.current?.querySelector<HTMLElement>("button.on");
    if (el) setPos({ left: el.offsetLeft, width: el.offsetWidth });
  }, [value, options.length]);
  return (
    <div className="seg3" ref={box}>
      <span className="thumb" style={{ left: pos.left, width: pos.width }} />
      {options.map(([v, l]) => (
        <button key={String(v)} className={v === value ? "on" : ""} onClick={() => onChange(v)}>{l}</button>
      ))}
    </div>
  );
}

/** Одометр: каждая цифра — лента 0–9, которая прокручивается пружиной. */
export function Odometer({ value }: { value: number | string }) {
  const s = String(value);
  const ref = useRef<HTMLSpanElement>(null);
  const [w, setW] = useState<Record<string, number>>({});
  useLayoutEffect(() => {
    const host = ref.current;
    if (!host) return;
    document.fonts.ready.then(() => {
      const m = document.createElement("span");
      m.style.cssText = "position:absolute;visibility:hidden;white-space:pre";
      host.parentNode?.appendChild(m);
      const out: Record<string, number> = {};
      for (const c of "0123456789") { m.textContent = c; out[c] = m.getBoundingClientRect().width; }
      m.remove();
      setW(out);
    });
  }, []);
  const [shown, setShown] = useState("0".repeat(s.length));
  useEffect(() => { const t = requestAnimationFrame(() => setShown(s)); return () => cancelAnimationFrame(t); }, [s]);
  return (
    <span className="odo" ref={ref}>
      {[...shown.padStart(s.length, "0").slice(-s.length)].map((c, i) => {
        const isDigit = c >= "0" && c <= "9";
        return isDigit ? (
          <span className="d" key={i} style={{ width: w[c] || undefined }}>
            <span className="strip" style={{ transform: `translateY(${-Number(c) * 1.02}em)` }}>
              {[..."0123456789"].map((x) => <b key={x}>{x}</b>)}
            </span>
          </span>
        ) : <span key={i}>{c}</span>;
      })}
    </span>
  );
}

/** Счётчик с плавным разгоном (expo out). */
export function CountUp({ value, dec = 0, dur = 1400 }: { value: number; dec?: number; dur?: number }) {
  const [v, setV] = useState(0);
  const from = useRef(0);
  useEffect(() => {
    const start = from.current, t0 = performance.now();
    let raf = 0;
    const step = (now: number) => {
      const p = Math.min(1, (now - t0) / dur), e = p === 1 ? 1 : 1 - Math.pow(2, -10 * p);
      const x = start + (value - start) * e;
      setV(x);
      from.current = x;
      if (p < 1) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [value, dur]);
  return <>{new Intl.NumberFormat("ru-RU", { minimumFractionDigits: dec, maximumFractionDigits: dec }).format(v)}</>;
}

export const countryName = (code: string) => {
  try { return code ? new Intl.DisplayNames(["ru"], { type: "region" }).of(code.toUpperCase()) ?? code : ""; } catch { return code; }
};

export function FlagCircle({ code, size = 62 }: { code: string; size?: number }) {
  const F = (Flags as Record<string, (p: { title?: string }) => ReactNode>)[code?.toUpperCase()];
  if (!F) return <span className="flagc none" style={{ width: size, height: size }}>{code || "?"}</span>;
  return <span className="flagc" style={{ width: size, height: size }}><F title={countryName(code)} /></span>;
}

export const APP_GLOW: Record<string, string> = { claude: "#D97757", chatgpt: "#19c37d", antigravity: "#4f8cff", cursor: "#e8e8f0" };

export function AppIcon({ id, name, icon, size = 44 }: { id: string; name: string; icon?: string; size?: number }) {
  const st: CSSProperties = { width: size, height: size, borderRadius: Math.round(size * 0.32) };
  return (
    <div className={`app-ico ${icon ? "real" : `${id} letter`}`} style={icon ? st : { ...st, ["--app-c" as string]: APP_GLOW[id] ?? "#7b4dff" }}>
      {icon ? <img src={icon} alt="" draggable={false} /> : <span className="mono-letter" style={{ fontSize: size * 0.38 }}>{name[0]}</span>}
    </div>
  );
}

export function Meter({ value, max = 120, seg = 18 }: { value: number | null; max?: number; seg?: number }) {
  const n = value == null ? 0 : Math.round((Math.min(value, max) / max) * seg);
  return (
    <div className="meter">
      {Array.from({ length: seg }, (_, i) => {
        const t = i / (seg - 1);
        return <i key={i} className={i < n ? "f" : ""} style={{ ["--c" as string]: `color-mix(in oklab,#3be8ff ${Math.round((1 - t) * 100)}%,#c8ff3d)`, transitionDelay: `${i * 28}ms` }} />;
      })}
    </div>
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
      setList((l) => [...l.slice(-3), { ...t, id }]);
      setTimeout(() => setList((l) => l.filter((x) => x.id !== id)), t.kind === "err" ? 8000 : 4500);
    };
  }, []);
  return (
    <div className="toasts">
      <AnimatePresence>
        {list.map((t) => (
          <motion.div key={t.id} className={`tile toast ${t.kind}`} layout
            initial={{ opacity: 0, y: 30, scale: 0.9, filter: "blur(6px)" }} animate={{ opacity: 1, y: 0, scale: 1, filter: "blur(0px)" }}
            exit={{ opacity: 0, x: 60, scale: 0.95 }} transition={{ type: "spring", stiffness: 380, damping: 28 }}
            onClick={() => setList((l) => l.filter((x) => x.id !== t.id))}>
            <span className="ti" /><span>{t.text}</span>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}

export function Sheet({ open, onClose, children }: { open: boolean; onClose: () => void; children: ReactNode }) {
  return (
    <AnimatePresence>
      {open && (
        <motion.div className="sheet-back" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={onClose}>
          <motion.div className="tile sheet" onClick={(e) => e.stopPropagation()}
            initial={{ y: 40, scale: 0.94, opacity: 0, filter: "blur(8px)" }} animate={{ y: 0, scale: 1, opacity: 1, filter: "blur(0px)" }}
            exit={{ y: 20, scale: 0.97, opacity: 0 }} transition={{ type: "spring", stiffness: 300, damping: 26 }}>
            {children}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

/** Живой график задержки: сглаженная линия, зоны «нет связи», пульс последней точки. */
export function LatencyChart({ points }: { points: [number, number | null][] }) {
  const ref = useRef<SVGSVGElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const drawn = useRef(false);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(() => { const r = el.getBoundingClientRect(); setSize({ w: r.width, h: r.height }); });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const N = 120;
  const { w: W, h: H } = size;
  const data: (number | null)[] = Array(Math.max(0, N - points.length)).fill(undefined).concat(points.map((p) => p[1]));
  const vals = data.filter((v): v is number => v != null);
  const YMAX = Math.max(280, Math.ceil((Math.max(0, ...vals) * 1.15) / 100) * 100);
  const L = 30, B = 16, cw = Math.max(1, W - L), ch = Math.max(1, H - B), dx = cw / (N - 1), y = (v: number) => ch - (v / YMAX) * ch;
  const segs: [number, number][][] = [];
  let cur: [number, number][] = [];
  data.forEach((v, i) => { if (v == null) { if (cur.length) segs.push(cur); cur = []; } else cur.push([L + i * dx, y(v)]); });
  if (cur.length) segs.push(cur);
  const smooth = (pts: [number, number][]) => pts.map((p, i) => { if (!i) return `M${p[0]},${p[1]}`; const q = pts[i - 1], mx = (q[0] + p[0]) / 2; return `C${mx},${q[1]} ${mx},${p[1]} ${p[0]},${p[1]}`; }).join("");
  const gaps: [number, number][] = [];
  let gs: number | null = null;
  data.forEach((v, i) => { if (v === null && gs == null) gs = i; if (v !== null && gs != null) { gaps.push([Math.max(0, gs - 1), i]); gs = null; } });
  if (gs != null) gaps.push([Math.max(0, gs - 1), N - 1]);
  const last = segs.length ? segs[segs.length - 1].slice(-1)[0] : null;
  useEffect(() => {
    if (drawn.current || !ref.current || !segs.length) return;
    drawn.current = true;
    ref.current.querySelectorAll<SVGPathElement>(".line").forEach((p) => {
      const l = p.getTotalLength();
      p.style.strokeDasharray = `${l}`; p.style.strokeDashoffset = `${l}`; p.getBoundingClientRect();
      p.style.transition = "stroke-dashoffset 1.6s cubic-bezier(.16,1,.3,1) .3s"; p.style.strokeDashoffset = "0";
      setTimeout(() => { p.style.strokeDasharray = ""; p.style.transition = ""; }, 2100);
    });
  });
  return (
    <svg className="plot" ref={ref} viewBox={`0 0 ${W || 1} ${H || 1}`} preserveAspectRatio="none">
      <defs>
        <linearGradient id="lg" x1="0" x2="1"><stop offset="0" style={{ stopColor: "var(--ch1)" }} /><stop offset=".55" style={{ stopColor: "var(--ch2)" }} /><stop offset="1" style={{ stopColor: "var(--ch3)" }} /></linearGradient>
        <linearGradient id="ag" x1="0" y1="0" x2="0" y2="1"><stop offset="0" style={{ stopColor: "var(--ch3)", stopOpacity: 0.3 }} /><stop offset="1" style={{ stopColor: "var(--ch1)", stopOpacity: 0 }} /></linearGradient>
        <pattern id="hatch" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="6" height="6" fill="rgba(255,93,108,.07)" /><rect width="2" height="6" fill="rgba(255,93,108,.35)" /></pattern>
      </defs>
      {W > 0 && <>
        {[YMAX / 2.8 | 0, (YMAX / 1.4) | 0].map((v) => { const r = Math.round(v / 50) * 50; return <g key={r}><line className="grid" x1={L} x2={W} y1={y(r)} y2={y(r)} /><text className="axis" x="0" y={y(r) + 3}>{r}</text></g>; })}
        {["−10 мин", "−5 мин", "сейчас"].map((t, i) => <text key={t} className="axis" x={i === 0 ? L : i === 1 ? L + cw / 2 : W} y={H - 2} textAnchor={i === 0 ? "start" : i === 1 ? "middle" : "end"}>{t}</text>)}
        {gaps.map(([a, b]) => <g className="gap" key={a}><rect x={L + a * dx} y="0" width={(b - a) * dx} height={ch} rx="3" /><line x1={L + a * dx} x2={L + a * dx} y1="0" y2={ch} /><line x1={L + b * dx} x2={L + b * dx} y1="0" y2={ch} /></g>)}
        {segs.map((s, i) => <g key={i}><path className="area" d={`${smooth(s)}L${s[s.length - 1][0]},${ch}L${s[0][0]},${ch}Z`} /><path className="line" d={smooth(s)} /></g>)}
        {last && <><circle className="halo" cx={last[0]} cy={last[1]} r="4" /><circle className="head" cx={last[0]} cy={last[1]} r="3.6" /></>}
        {!segs.length && <text className="axis" x={W / 2} y={ch / 2} textAnchor="middle">данных пока нет</text>}
      </>}
    </svg>
  );
}

export const quality = (ms: number | null | undefined): [string, string] =>
  ms == null ? ["st-idle", "нет связи"] : ms < 250 ? ["st-on", "отлично"] : ms < 600 ? ["st-direct", "нормально"] : ["st-direct", "медленно"];

export const I = {
  home: <path d="M4 10.5 12 4l8 6.5V19a1 1 0 0 1-1 1h-4.5v-5h-5v5H5a1 1 0 0 1-1-1z" />,
  proxy: <><circle cx="12" cy="12" r="8.5" /><path d="M3.5 12h17M12 3.5c2.4 2.3 3.6 5.1 3.6 8.5s-1.2 6.2-3.6 8.5c-2.4-2.3-3.6-5.1-3.6-8.5S9.6 5.8 12 3.5z" /></>,
  apps: <><rect x="4" y="4" width="6.5" height="6.5" rx="2" /><rect x="13.5" y="4" width="6.5" height="6.5" rx="2" /><rect x="4" y="13.5" width="6.5" height="6.5" rx="2" /><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="3.25" /></>,
  traffic: <><path d="M4 16c2.5 0 2.5-8 5-8s2.5 8 5 8 2.5-8 5-8" /><path d="M4 20h16" /></>,
  settings: <><circle cx="12" cy="12" r="3" /><path d="M12 3.5v2M12 18.5v2M3.5 12h2M18.5 12h2M6 6l1.4 1.4M16.6 16.6 18 18M6 18l1.4-1.4M16.6 7.4 18 6" /></>,
  shield: <><path d="M12 3 4.5 6v5.5c0 4.6 3.1 8.2 7.5 9.5 4.4-1.3 7.5-4.9 7.5-9.5V6z" /><path d="m8.8 12 2.3 2.3 4.3-4.6" /></>,
  gauge: <><path d="M4.5 16a8 8 0 1 1 15 0" /><path d="m12 13 3.5-4" /></>,
  restart: <><path d="M20 11a8 8 0 1 0-2.3 5.7" /><path d="M20 5v6h-6" /></>,
  play: <path d="M8 5.5v13l10.5-6.5z" />,
  refresh: <><path d="M20 11a8 8 0 0 0-14.7-4.3M4 5v4h4M4 13a8 8 0 0 0 14.7 4.3M20 19v-4h-4" /></>,
  pc: <><rect x="3.5" y="5" width="17" height="11" rx="2" /><path d="M8 19.5h8M12 16v3.5" /></>,
  star: <path d="M12 3c.6 4.6 3.4 7.4 8 8-4.6.6-7.4 3.4-8 8-.6-4.6-3.4-7.4-8-8 4.6-.6 7.4-3.4 8-8z" />,
  up: <path d="m6 15 6-6 6 6" />, down: <path d="m6 9 6 6 6-6" />, x: <path d="m6 6 12 12M18 6 6 18" />,
  plus: <path d="M12 5v14M5 12h14" />,
  win: <><rect x="3" y="4.5" width="18" height="13" rx="2.5" /><path d="M8 20h8M3 13.5h18" /></>,
  term: <><rect x="3" y="4.5" width="18" height="15" rx="2.5" /><path d="m7 10 3 2.5L7 15M12.5 15H17" /></>,
  pen: <><path d="M14.5 4.5 19.5 9.5 9 20H4v-5z" /><path d="m12 7 5 5" /></>,
  env: <><path d="M4 7h16M4 12h10M4 17h7" /></>,
  info: <><circle cx="12" cy="12" r="9" /><path d="M12 11v5M12 8h.01" /></>,
};
export const Ico = ({ d, className }: { d: ReactNode; className?: string }) => <svg viewBox="0 0 24 24" className={className}>{d}</svg>;

import { useEffect, useRef, useState, type PointerEvent } from "react";
import { drawTrack } from "../glass/draw";
import { pressedLens, saturate, scaleOptics, sliderOptics } from "../glass/lens";
import { PRESS, stepSpring, type Spring } from "../glass/springs";
import { useGlassCanvas } from "../glass/useGlassCanvas";

// Пропорции и физика переключателя из Liquid Glass UI (MIT, см. glass/LICENSE).
const TRACK = { w: 137, h: 60 };
const KNOB = { w: 81, h: 51 };
const PAD = (TRACK.h - KNOB.h) / 2;
const MARGIN = { x: 60, top: 50, bottom: 130 };
const TRAVEL = TRACK.w - KNOB.w - PAD * 2;
const LENS = 1.55;
const LIME = "#c8ff3d";

/** Главный выключатель: ручка превращается в стеклянную линзу, пока едет по дорожке. Можно нажать или перетащить. */
export function PowerSwitch({ on, onToggle, height = 84 }: { on: boolean; onToggle: () => Promise<unknown>; height?: number }) {
  const [want, setWant] = useState<boolean | null>(null);
  const [ready, setReady] = useState(false);
  const alive = useRef(true);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);
  const shown = want ?? on;
  const unit = height / TRACK.h;
  const w = TRACK.w * unit;
  const sim = useRef({ pos: { x: on ? 1 : 0, v: 0 } as Spring, press: { x: 0, v: 0 } as Spring, pressed: false, drag: null as number | null, drawn: false });
  const drag = useRef<{ id: number; x: number; from: number; moved: boolean } | null>(null);
  const handled = useRef(false);

  const canvasRef = useGlassCanvas({
    width: (TRACK.w + MARGIN.x * 2) * unit,
    height: (TRACK.h + MARGIN.top + MARGIN.bottom) * unit,
    unit,
    step(dt, reduced) {
      const s = sim.current;
      const target = s.drag ?? (shown ? 1 : 0);
      if (reduced) {
        const press = s.pressed ? 1 : 0;
        const changed = s.pos.x !== target || s.press.x !== press;
        s.pos = { x: target, v: 0 };
        s.press = { x: press, v: 0 };
        return changed; // без плавности, но ручка всё равно идёт за мышью
      }
      const travelling = s.drag === null && Math.abs(s.pos.x - target) > 0.08;
      const a = s.drag !== null ? stepSpring(s.pos, target, 40, 1, dt) : stepSpring(s.pos, target, 15, 0.7, dt);
      const b = stepSpring(s.press, s.pressed || travelling ? 1 : 0, PRESS.omega, PRESS.zeta, dt);
      return a || b;
    },
    draw(bg, tokens) {
      const s = sim.current;
      if (!s.drawn) { s.drawn = true; queueMicrotask(() => alive.current && setReady(true)); }
      drawTrack(bg, {
        x: MARGIN.x * unit, y: (MARGIN.top + TRACK.h / 2) * unit, length: w, height, fillEnd: (MARGIN.x + TRACK.w) * unit,
        track: tokens.track, accent: LIME, fillOpacity: saturate(s.pos.x),
      });
      const o = { ...scaleOptics(sliderOptics, (KNOB.h * LENS) / 120), refraction: 26, cornerRadius: 999 };
      return {
        ...pressedLens(s.press.x, KNOB, { w: KNOB.w * LENS, h: KNOB.h * LENS }, 1, o),
        x: MARGIN.x + PAD + KNOB.w / 2 + s.pos.x * TRAVEL, y: MARGIN.top + TRACK.h / 2,
        frostCenter: "#ffffff", frostEdge: "#e9ebef",
      };
    },
  }, `${shown} ${height}`);

  const toggle = async () => {
    if (want !== null) return;
    setWant(!on);
    try { await onToggle(); } finally { if (alive.current) setWant(null); }
  };
  const down = (e: PointerEvent<HTMLButtonElement>) => {
    if (want !== null || e.button !== 0 || drag.current) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    sim.current.pressed = true;
    drag.current = { id: e.pointerId, x: e.clientX, from: on ? 1 : 0, moved: false };
  };
  const move = (e: PointerEvent<HTMLButtonElement>) => {
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    const dx = e.clientX - d.x;
    if (!d.moved && Math.abs(dx) < 3) return;
    d.moved = true;
    sim.current.drag = saturate(d.from + dx / (TRAVEL * unit));
  };
  const up = (e: PointerEvent<HTMLButtonElement>) => {
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    drag.current = null;
    const s = sim.current;
    const next = d.moved ? (s.drag ?? 0) > 0.5 : !on;
    s.pressed = false;
    s.drag = null;
    if (e.type === "pointercancel") return;
    handled.current = true; // следом придёт click от этого же нажатия
    setTimeout(() => { handled.current = false; }, 0);
    if (next !== on) toggle();
  };

  return (
    <button type="button" role="switch" aria-checked={shown} aria-label="Прокси для программ" aria-busy={want !== null}
      className={`power ${ready ? "glass" : ""}`} style={{ width: w, height }}
      onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}
      onClick={() => { if (!handled.current) toggle(); }}>
      <span className="power-knob"
        style={{ width: KNOB.w * unit, height: KNOB.h * unit, left: PAD * unit, top: PAD * unit, transform: shown ? `translateX(${TRAVEL * unit}px)` : undefined }} />
      <canvas ref={canvasRef} aria-hidden="true"
        style={{ left: -MARGIN.x * unit, top: -MARGIN.top * unit, width: (TRACK.w + MARGIN.x * 2) * unit, height: (TRACK.h + MARGIN.top + MARGIN.bottom) * unit }} />
    </button>
  );
}

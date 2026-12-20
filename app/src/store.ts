import { useCallback, useEffect, useState } from "react";
import { api, on, type State } from "./api";

/** Общее состояние программы: подгружается при старте и обновляется событиями из Rust. */
export function useAppState() {
  const [st, update] = useState<State | null>(null);
  const setSt = useCallback((next: State) => {
    update((prev) => prev && prev.revision > next.revision ? prev : next);
  }, []);
  useEffect(() => {
    api.state().then(setSt).catch(() => {});
    const off = on<State>("state", setSt);
    const t = setInterval(() => document.hasFocus() && api.state().then(setSt).catch(() => {}), 10000);
    return () => { off(); clearInterval(t); };
  }, []);
  return [st, setSt] as const;
}

export function useLatency() {
  const [pts, setPts] = useState<[number, number | null][]>([]);
  useEffect(() => {
    api.latency().then(setPts).catch(() => {});
    return on<[number, number | null]>("latency", (p) => setPts((l) => [...l.slice(-119), p]));
  }, []);
  return pts;
}

/** Тема: системная, светлая или тёмная. */
export function useTheme(theme: string | undefined) {
  const [sysDark, setSysDark] = useState(() => matchMedia("(prefers-color-scheme: dark)").matches);
  useEffect(() => {
    const m = matchMedia("(prefers-color-scheme: dark)");
    const f = () => setSysDark(m.matches);
    m.addEventListener("change", f);
    return () => m.removeEventListener("change", f);
  }, []);
  const dark = theme === "dark" || (theme !== "light" && sysDark);
  useEffect(() => { document.documentElement.dataset.theme = dark ? "dark" : "light"; }, [dark]);
  return dark;
}

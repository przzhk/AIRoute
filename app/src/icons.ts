import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

/** Настоящие значки программ (извлекаются из их exe на этом компьютере). */
let cache: Record<string, string> | null = null;
const subs = new Set<(m: Record<string, string>) => void>();

export function loadIcons(refresh = false) {
  return invoke<Record<string, string>>("get_app_icons", { refresh })
    .then((m) => {
      cache = { ...(cache ?? {}), ...m };
      subs.forEach((f) => f(cache!));
      return cache;
    })
    .catch(() => cache ?? {});
}

export function useAppIcons() {
  const [icons, setIcons] = useState<Record<string, string>>(cache ?? {});
  useEffect(() => {
    subs.add(setIcons);
    if (!cache) loadIcons();
    return () => { subs.delete(setIcons); };
  }, []);
  return icons;
}

// Найденное обновление и ход его загрузки. Подписка одна на окно и не снимается:
// программа присылает «есть версия» один раз, и открытые позже «Настройки» должны об этом знать.
import { useSyncExternalStore } from "react";
import { on } from "../ipc/events";
import type { Events } from "../ipc/types";

export type Update = { found: Events["update"] | null; percent: number | null };

let snapshot: Update = { found: null, percent: null };
let started = false;
const listeners = new Set<() => void>();
const set = (next: Partial<Update>) => {
    snapshot = { ...snapshot, ...next };
    listeners.forEach((f) => f());
};

const subscribe = (listener: () => void) => {
    listeners.add(listener);
    if (!started) {
        started = true;
        on("update", (found) => set({ found }));
        on("update_progress", ({ percent }) => set({ percent }));
    }
    return () => { listeners.delete(listener); };
};

export const useUpdate = () => useSyncExternalStore(subscribe, () => snapshot);
/** Загрузка не удалась: линию хода больше не показывать. */
export const clearProgress = () => set({ percent: null });

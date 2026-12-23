// Найденное обновление и ход его загрузки. Подписка одна на окно и не снимается:
// программа присылает «есть версия» один раз, и открытые позже «Настройки» должны об этом знать.
import { useSyncExternalStore } from "react";
import { api } from "../ipc/api";
import { on } from "../ipc/events";
import type { Events } from "../ipc/types";
import { errText } from "../lib/format";

export type Update = {
    found: Events["update"] | null;
    percent: number | null;
    /** Нажали «Обновить»; при удаче программа перезапустится, не ответив. */
    installing: boolean;
    error: string | null;
};

let snapshot: Update = { found: null, percent: null, installing: false, error: null };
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
/** Что ответила кнопка «Проверить»: идущую загрузку это не трогает. */
export const noteFound = (found: Events["update"] | null) => {
    if (!snapshot.installing) set({ found, error: null });
};

/** Скачать и установить обновление. Ход и причина неудачи видны в панели, где бы её ни открыли. */
export function startUpdate() {
    set({ installing: true, percent: null, error: null });
    api.installUpdate().catch((e) => set({ installing: false, percent: null, error: errText(e) }));
}

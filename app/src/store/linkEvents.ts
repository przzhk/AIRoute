// Журнал связи: последние события с запуска программы, новые сверху. Подписка одна на окно.
import { useEffect, useSyncExternalStore } from "react";
import { api } from "../ipc/api";
import { on } from "../ipc/events";
import type { LinkEvent } from "../ipc/types";
import { quietly } from "../lib/quietly";

const LIMIT = 50;
let events: LinkEvent[] = [];
let started = false;
const listeners = new Set<() => void>();

const add = (more: LinkEvent[]) => {
    const seen = new Set<string>();
    events = [...more, ...events]
        .filter((e) => { const key = `${e.ts} ${e.kind} ${e.text}`; return !seen.has(key) && !!seen.add(key); })
        .sort((a, b) => b.ts - a.ts)
        .slice(0, LIMIT);
    listeners.forEach((f) => f());
};

const subscribe = (listener: () => void) => {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
};

export function useLinkEvents() {
    useEffect(() => {
        if (started) return;
        started = true;
        on("link_event", (e) => add([e]));
        quietly(api.events(), add);
    }, []);
    return useSyncExternalStore(subscribe, () => events);
}

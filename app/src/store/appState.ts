// Общее состояние программы одно на окно: подгружается при старте и обновляется событиями и командами.
import { useEffect, useSyncExternalStore } from "react";
import { flagsReady } from "../components/flags";
import { api } from "../ipc/api";
import { on } from "../ipc/events";
import type { State } from "../ipc/types";
import { same } from "../lib/equal";
import { quietly } from "../lib/quietly";

let snapshot: State | null = null;
let revision = -1;
// Окно показывает первое состояние, когда приехали флаги: страна не мигает значком глобуса.
let flagsLoaded = false;
const listeners = new Set<() => void>();
const notify = () => listeners.forEach((f) => f());

flagsReady.then(() => {
    flagsLoaded = true;
    notify();
});

/** Новое состояние. Старое по номеру отбрасывается; отличающееся только номером ничего не перерисовывает. */
export function publish(next: State) {
    if (next.revision < revision) return;
    revision = next.revision;
    if (snapshot && same(snapshot, { ...next, revision: snapshot.revision })) return;
    snapshot = next;
    notify();
}

const subscribe = (listener: () => void) => {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
};
const read = () => (flagsLoaded ? snapshot : null);

export function useAppState() {
    useEffect(() => {
        const load = () => quietly(api.state(), publish);
        load();
        const off = on("state", publish);
        const poll = setInterval(() => document.hasFocus() && load(), 10000);
        return () => {
            off();
            clearInterval(poll);
        };
    }, []);
    return useSyncExternalStore(subscribe, read);
}

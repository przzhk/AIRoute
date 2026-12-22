import { listen } from "@tauri-apps/api/event";
import type { Events } from "./types";

/** Подписка на событие программы. Возвращает отписку, которую можно отдать из useEffect. */
export function on<E extends keyof Events>(event: E, cb: (payload: Events[E]) => void) {
    const off = listen<Events[E]>(event, (e) => cb(e.payload));
    return () => { off.then((f) => f()); };
}

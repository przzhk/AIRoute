// Данные из Rust, которые собираются долго: держим последнюю копию и раздаём её всем экранам.
import { useEffect, useSyncExternalStore } from "react";
import { api } from "../ipc/api";

function shared<T>(fetch: (refresh: boolean) => Promise<Record<string, T>>) {
    const empty: Record<string, T> = {};
    let cache: Record<string, T> | null = null;
    // Первый запрос ещё в пути: второй экран ждёт его, а не заставляет программу собирать всё заново.
    let pending: Promise<void> | null = null;
    const listeners = new Set<() => void>();
    const load = (refresh: boolean) =>
        fetch(refresh)
            .then((m) => {
                cache = { ...cache, ...m };
                listeners.forEach((f) => f());
            })
            .catch(() => {});
    const subscribe = (listener: () => void) => {
        listeners.add(listener);
        return () => { listeners.delete(listener); };
    };
    const use = () => {
        const value = useSyncExternalStore(subscribe, () => cache ?? empty);
        useEffect(() => {
            if (!cache) pending ??= load(false).finally(() => { pending = null; });
        }, []);
        return value;
    };
    return { load, use };
}

const icons = shared(api.appIcons);
const installed = shared(api.installedApps);

/** Настоящие значки программ (извлекаются из их exe на этом компьютере). */
export const useAppIcons = icons.use;
/** Какие программы установлены. Пока ответа нет, ключа нет. */
export const useInstalled = installed.use;
export const refreshApps = () => Promise.all([icons.load(true), installed.load(false)]);

// Общие часы: один таймер на всех, и только пока кто-то показывает зависящее от времени.
import { useSyncExternalStore } from "react";

const listeners = new Set<() => void>();
let timer: ReturnType<typeof setInterval> | undefined;

const subscribe = (listener: () => void) => {
    listeners.add(listener);
    timer ??= setInterval(() => listeners.forEach((f) => f()), 1000);
    return () => {
        listeners.delete(listener);
        if (listeners.size) return;
        clearInterval(timer);
        timer = undefined;
    };
};

/** Значение, зависящее от времени: компонент перерисовывается, только когда оно меняется. */
export const useClock = <T extends string | number | null>(read: () => T) => useSyncExternalStore(subscribe, read);

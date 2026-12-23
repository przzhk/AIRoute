import { useCallback, useEffect, useState } from "react";
import { api } from "../ipc/api";
import { on } from "../ipc/events";
import type { Stats } from "../ipc/types";
import { same } from "../lib/equal";
import { quietly } from "../lib/quietly";

/** Трафик: программа присылает его каждые 2 секунды, перерисовка только когда цифры изменились. */
export function useStats() {
    const [stats, setStats] = useState<Stats | null>(null);
    const update = useCallback((next: Stats) => setStats((prev) => (prev && same(prev, next) ? prev : next)), []);
    const reload = useCallback(() => quietly(api.stats(), update), [update]);
    useEffect(() => {
        reload();
        return on("stats", update);
    }, []);
    return { stats, reload };
}

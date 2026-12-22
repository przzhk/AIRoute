import { useEffect, useState } from "react";
import { api } from "../ipc/api";
import { on } from "../ipc/events";
import type { LatencyPoint } from "../ipc/types";
import { quietly } from "../lib/quietly";

/** Задержка за последние 10 минут. Подписывается тот, кто её показывает: новый замер перерисовывает только его. */
export function useLatency() {
    const [points, setPoints] = useState<LatencyPoint[]>([]);
    useEffect(() => {
        quietly(api.latency(), setPoints);
        return on("latency", (p) => setPoints((list) => [...list.slice(-119), p]));
    }, []);
    return points;
}

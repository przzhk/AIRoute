import { useState } from "react";
import { api } from "../../ipc/api";
import { toastError } from "../../lib/run";

/** Замер скорости по кнопке; последний результат помнится между запусками. */
export function useSpeed() {
    const [speed, setSpeed] = useState<number | null>(() => { const v = localStorage.getItem("speed"); return v ? Number(v) : null; });
    const [speeding, setSpeeding] = useState(false);
    const measure = async () => {
        setSpeeding(true);
        try {
            const v = await api.speed();
            setSpeed(v);
            localStorage.setItem("speed", String(v));
        } catch (e) { toastError(e); }
        setSpeeding(false);
    };
    return { speed, speeding, measure };
}

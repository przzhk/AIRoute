import { useRef, useState } from "react";
import { api } from "../ipc/api";
import type { CheckItem } from "../ipc/types";
import { toastError } from "../lib/run";

/** Проверка прокси. Считается только последний запуск: ответ прежнего, пришедший позже, не затирает новый. */
export function useChecks() {
    const [items, setItems] = useState<CheckItem[] | null>(null);
    const [checking, setChecking] = useState(false);
    const latest = useRef(0);

    const check = async () => {
        const turn = ++latest.current;
        setChecking(true);
        let result: CheckItem[] | null = null;
        try { result = await api.checks(); } catch (e) { toastError(e); }
        if (turn !== latest.current) return null;
        if (result) setItems(result);
        setChecking(false);
        return result;
    };
    const clear = () => setItems(null);

    return { items, checking, check, clear };
}

import { useEffect, useState } from "react";
import { api } from "../ipc/api";
import type { State } from "../ipc/types";
import { quietly } from "../lib/quietly";
import { publish } from "../store/appState";

/** Мастер открывается сам только при первом запуске. Решаем один раз: прокси появится уже на первом шаге. */
export function useSetupWizard(st: State | null) {
    const [setup, setSetup] = useState<boolean | null>(null);
    const first = !!st && !st.setupDone && !st.proxies.length;
    const loaded = !!st;
    useEffect(() => { if (loaded) setSetup((s) => s ?? first); }, [loaded]);
    const open = () => setSetup(true);
    const close = () => {
        setSetup(false);
        quietly(api.set("setupDone", true), (r) => publish(r.state));
    };
    return { inSetup: setup ?? first, open, close };
}

import { useEffect, useState } from "react";
import type { Theme } from "../ipc/types";

/** Тема: системная, светлая или тёмная. */
export function useTheme(theme: Theme | undefined) {
    const [sysDark, setSysDark] = useState(() => matchMedia("(prefers-color-scheme: dark)").matches);
    useEffect(() => {
        const m = matchMedia("(prefers-color-scheme: dark)");
        const f = () => setSysDark(m.matches);
        m.addEventListener("change", f);
        return () => m.removeEventListener("change", f);
    }, []);
    const dark = theme === "dark" || (theme !== "light" && sysDark);
    useEffect(() => { document.documentElement.dataset.theme = dark ? "dark" : "light"; }, [dark]);
}

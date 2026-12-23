import { useEffect, useState } from "react";
import { api } from "../ipc/api";
import { capitalize, errText } from "../lib/format";

export type ProxyParts = { scheme: string; host: string; port: string; user: string; pass: string };
const EMPTY: ProxyParts = { scheme: "http", host: "", port: "", user: "", pass: "" };

const join = (f: ProxyParts) => {
    if (!f.host.trim() || !f.port.trim()) return "";
    const auth = f.user ? `${encodeURIComponent(f.user)}:${encodeURIComponent(f.pass)}@` : "";
    return `${f.scheme}://${auth}${f.host.trim()}:${f.port.trim()}`;
};

/** Черновик прокси: одной строкой или по полям. Разбирает и проверяет строку сама программа. */
export function useProxyDraft() {
    const [manual, setManual] = useState(false);
    const [line, setLine] = useState("");
    const [fields, setFields] = useState(EMPTY);
    const [seen, setSeen] = useState<{ raw: string; ok: boolean; text: string } | null>(null);
    const raw = manual ? join(fields) : line.trim();
    useEffect(() => {
        if (!raw) return setSeen(null);
        let live = true;
        // ждём паузы в наборе, чтобы не разбирать каждую букву
        const t = setTimeout(() => api.parse(raw)
            .then((p) => live && setSeen({ raw, ok: true, text: `Распознано: ${p.display}` }))
            .catch((e) => live && setSeen({ raw, ok: false, text: capitalize(errText(e)) })), 200);
        return () => {
            live = false;
            clearTimeout(t);
        };
    }, [raw]);
    const now = seen?.raw === raw ? seen : null;
    const reset = () => {
        setLine("");
        setFields(EMPTY);
    };
    return { raw, manual, setManual, line, setLine, fields, setFields, seen: now, ok: !!now?.ok, reset };
}

export type ProxyDraft = ReturnType<typeof useProxyDraft>;

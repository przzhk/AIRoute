// Адреса и сайты: что входит в список, что через него прошло, и свои адреса.
import { useState, type FormEvent } from "react";
import { Button } from "../components/Button";
import { Panel } from "../components/Panel";
import { api } from "../ipc/api";
import type { HostStat } from "../ipc/types";
import { fmtBytes } from "../lib/format";
import { toastError } from "../lib/run";
import { publish } from "../store/appState";
import { toast } from "../components/toast";
import { Block } from "./programs/Block";

const FIRST = 12;

export function Addresses({ domains }: { domains: string[] }) {
    const [all, setAll] = useState(false);
    return (
        <Block title="Адреса">
            <ul className="domains">{(all ? domains : domains.slice(0, FIRST)).map((d) => <li key={d} className="mono">{d}</li>)}</ul>
            {domains.length > FIRST && (
                <button type="button" className="link" aria-expanded={all} onClick={() => setAll(!all)}>{all ? "Свернуть" : `Показать все ${domains.length}`}</button>
            )}
        </Block>
    );
}

export function SiteTable({ hosts }: { hosts: HostStat[] }) {
    const [all, setAll] = useState(false);
    const max = Math.max(1, ...hosts.map((h) => h.up + h.down));
    return (
        <>
            <table className="sites">
                <thead><tr><th>Сайт</th><th className="n">Трафик</th><th className="n">Соединений</th></tr></thead>
                <tbody>
                    {(all ? hosts : hosts.slice(0, 5)).map((h) => (
                        <tr key={h.host}>
                            <td>
                                <span className="host"><span className="mono clip" title={h.host}>{h.host}</span>{h.errors > 0 && <span className="bad">ошибок: {h.errors}</span>}</span>
                                <span className="bar" style={{ transform: `scaleX(${Math.max(0.01, (h.up + h.down) / max)})` }} />
                            </td>
                            <td className="n">{fmtBytes(h.up + h.down)}</td>
                            <td className="n">{h.conns}</td>
                        </tr>
                    ))}
                </tbody>
            </table>
            {hosts.length > 5 && <button type="button" className="link" aria-expanded={all} onClick={() => setAll(!all)}>{all ? "Свернуть" : `Показать все ${hosts.length}`}</button>}
        </>
    );
}

/** Свои адреса. Проверяет их сама программа и говорит, что пропустила: это остаётся под полем, пока его не правят. */
export function OwnAddresses({ saved, hosts }: { saved: string; hosts: HostStat[] }) {
    // null — поле показывает то, что сохранено: программа приводит адреса к своему виду
    const [draft, setDraft] = useState<string | null>(null);
    const [skipped, setSkipped] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);
    const text = draft ?? saved;
    const save = async (e: FormEvent) => {
        e.preventDefault();
        setBusy(true);
        try {
            const r = await api.setExtra(text);
            publish(r.state);
            const bad = (r.msgs ?? []).find((m) => /не похоже/i.test(m)) ?? null;
            setSkipped(bad);
            setDraft(null);
            if (!bad) toast("Свои адреса сохранены");
        } catch (error) { toastError(error); }
        setBusy(false);
    };
    return (
        <Panel pad>
            <form onSubmit={save}>
                <label className="field">
                    <span>По одному на строку. Поддомены идут вместе с адресом</span>
                    <textarea className="input mono" rows={3} value={text} placeholder="example.com" spellCheck={false}
                        onChange={(e) => { setDraft(e.target.value); setSkipped(null); }} />
                </label>
                <div className="own-foot">
                    <p className="warn" role="status">{skipped}</p>
                    <Button type="submit" busy={busy} disabled={text === saved}>Сохранить список</Button>
                </div>
            </form>
            {hosts.length > 0 && <SiteTable hosts={hosts} />}
        </Panel>
    );
}

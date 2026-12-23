import { useState, type FormEvent } from "react";
import { Button } from "../components/Button";
import { Panel } from "../components/Panel";
import { ProxyFields } from "../components/ProxyFields";
import { toast } from "../components/toast";
import { useProxyDraft } from "../components/useProxyDraft";
import { api } from "../ipc/api";
import { run } from "../lib/run";

export function AddProxyForm({ autoFocus }: { autoFocus?: boolean }) {
    const draft = useProxyDraft();
    const [name, setName] = useState("");
    const [busy, setBusy] = useState(false);
    const add = async (e: FormEvent) => {
        e.preventDefault();
        if (!draft.ok || busy) return;
        setBusy(true);
        if (await run(api.addProxy(draft.raw, name))) {
            draft.reset();
            setName("");
            toast("Прокси добавлен");
        }
        setBusy(false);
    };
    return (
        <Panel pad>
            <form onSubmit={add}>
                <ProxyFields draft={draft} autoFocus={autoFocus} />
                <div className="addrow">
                    <label className="field grow"><span>Название, если нужно</span>
                        <input className="input" value={name} onChange={(e) => setName(e.target.value)} placeholder="Например, Германия" /></label>
                    <Button type="submit" variant="primary" busy={busy} disabled={!draft.ok}>Добавить</Button>
                </div>
            </form>
        </Panel>
    );
}

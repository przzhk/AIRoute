import { useState, type FormEvent } from "react";
import { ProxyFields } from "../components/ProxyFields";
import { toast } from "../components/toast";
import { useProxyDraft } from "../components/useProxyDraft";
import { api } from "../ipc/api";
import { run } from "../lib/run";

export function AddProxyForm() {
    const draft = useProxyDraft();
    const [name, setName] = useState("");
    const add = async (e: FormEvent) => {
        e.preventDefault();
        if (!draft.ok || !(await run(api.addProxy(draft.raw, name)))) return;
        draft.reset();
        setName("");
        toast("Прокси добавлен");
    };
    return (
        <form className="panel pad" onSubmit={add}>
            <ProxyFields draft={draft} />
            <div className="addrow">
                <label className="field grow"><span>Название, если нужно</span>
                    <input className="input" value={name} onChange={(e) => setName(e.target.value)} placeholder="Например, Германия" /></label>
                <button className="btn primary" disabled={!draft.ok}>Добавить</button>
            </div>
        </form>
    );
}

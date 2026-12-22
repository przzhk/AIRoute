import { useState } from "react";
import { AppIcon } from "../components/AppIcon";
import { Row } from "../components/Row";
import { Switch } from "../components/Switch";
import { api } from "../ipc/api";
import type { State } from "../ipc/types";
import { run, setOption } from "../lib/run";
import { TrafficPanel } from "./TrafficPanel";

function ExtraDomains({ saved }: { saved: string }) {
    const [text, setText] = useState(saved);
    return (
        <form className="panel pad" onSubmit={(e) => { e.preventDefault(); run(api.setExtra(text)); }}>
            <label className="field"><span>По одному на строку</span>
                <textarea className="input mono" rows={3} value={text} onChange={(e) => setText(e.target.value)} placeholder="example.com" spellCheck={false} /></label>
            <div className="btns end"><button className="btn" disabled={text === saved}>Сохранить список</button></div>
        </form>
    );
}

export default function Sites({ st }: { st: State }) {
    return (
        <main className="page">
            <header className="ph">
                <div><h1>Адреса и трафик</h1><p>Через прокси идут адреса из списка и их поддомены. Сейчас в списке: {st.domains.length}.</p></div>
            </header>

            <section className="panel rows">
                {st.groups.map((g) => (
                    <Row key={g.id} lead={<AppIcon id={g.id} size={32} />} title={g.name} desc={g.hint}>
                        <Switch label={g.name} on={!!st.groupsOn[g.id]} onChange={(v) => setOption(`group:${g.id}`, v)} />
                    </Row>
                ))}
            </section>

            <h2 className="sec">Ещё сервисы</h2>
            <div className="chips">
                {st.presets.map((p) => (
                    <button key={p.id} className="pchip" aria-pressed={!!st.presetsOn[p.id]} title={p.domains.join(", ")}
                        onClick={() => setOption(`preset:${p.id}`, !st.presetsOn[p.id])}><AppIcon id={p.id} size={20} />{p.name}</button>
                ))}
            </div>

            <h2 className="sec">Свои адреса</h2>
            <ExtraDomains saved={st.extraDomains} />

            <TrafficPanel />
        </main>
    );
}

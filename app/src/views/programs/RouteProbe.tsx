import { useEffect, useState, type FormEvent } from "react";
import { Button } from "../../components/Button";
import { I, Ico } from "../../components/Ico";
import { api } from "../../ipc/api";
import type { Group, Route, State } from "../../ipc/types";
import { errText } from "../../lib/format";
import { run } from "../../lib/run";
import { covers, splitAddresses } from "../../lib/listTraffic";
import { routeAnswer } from "../../lib/verdict";

type Seen = { q: string; route?: Route; error?: string };

/** Спрашивает программу, куда пойдёт набранный адрес, после паузы в наборе и после смены списков. */
function useRoute(q: string, st: State) {
    const [seen, setSeen] = useState<Seen | null>(null);
    useEffect(() => {
        if (!q) return setSeen(null);
        let live = true;
        const t = setTimeout(() => api.routeOf(q)
            .then((route) => live && setSeen({ q, route }))
            .catch((e) => live && setSeen({ q, error: errText(e) })), 250);
        return () => {
            live = false;
            clearTimeout(t);
        };
    }, [q, st.domains, st.extraDomains, st.groupsOn, st.presetsOn]);
    return seen?.q === q ? seen : null;
}

function answer(route: Route, st: State) {
    const groups: Group[] = [...st.groups, ...st.presets];
    const enabled = (g: Group) => (st.groups.includes(g) ? st.groupsOn[g.id] : st.presetsOn[g.id]);
    const list = groups.find((g) => g.id === route.group)?.name ?? null;
    const off = route.route === "direct" ? groups.find((g) => !enabled(g) && g.domains.some((d) => covers(d, route.host)))?.name : null;
    return routeAnswer(route, { on: st.on, phase: st.link.phase, list, offList: off ?? null });
}

/** «Куда идёт адрес?»: набрали сайт — и сразу видно, через прокси он, напрямую или не открывается, и почему. */
export function RouteProbe({ st }: { st: State }) {
    const [text, setText] = useState("");
    const [asked, setAsked] = useState(false);
    const q = text.trim();
    const seen = useRoute(q, st);
    const a = seen?.route ? answer(seen.route, st) : null;
    // пока печатают начало адреса, не ругаемся: ошибка после точки или Enter
    const error = seen?.error && (asked || q.includes(".")) ? seen.error : null;
    const submit = (e: FormEvent) => {
        e.preventDefault();
        setAsked(true);
    };
    const add = (host: string) => run(api.setExtra([...splitAddresses(st.extraDomains), host].join("\n")));

    return (
        <form className="probe" onSubmit={submit} role="search">
            <label className="probe-field">
                <Ico d={I.search} />
                <input className="input" value={text} onChange={(e) => { setText(e.target.value); setAsked(false); }} aria-label="Куда идёт адрес?"
                    placeholder="Куда идёт адрес? Например, claude.ai" spellCheck={false} autoComplete="off" />
            </label>
            <div role="status">
                {a && (
                    <div className="probe-answer">
                        <p><b className={`st st-${a.tone}`}>{a.title}</b> <span className="mono probe-host" title={seen!.route!.host}>{seen!.route!.host}</span></p>
                        <p className="why">{a.text}</p>
                        {a.addable && <Button size="s" onClick={() => add(seen!.route!.host)}>Добавить в свои адреса</Button>}
                    </div>
                )}
                {error && <p className="probe-answer bad">{error}</p>}
            </div>
        </form>
    );
}

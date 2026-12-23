// Весь текст поля. Стоит в двух слоях: светлый на нейтральном поле и чернильный внутри заливки,
// поэтому цвет букв меняется ровно по краю разливающегося цвета. Второй слой для чтения с экрана скрыт.
import { countryName, listText } from "../../lib/format";
import type { State } from "../../ipc/types";
import { useClock } from "../../store/clock";
import type { Layout } from "./geometry";
import type { Station } from "./stations";
import { explain, type Facts, proxyLabel, stateWord } from "./words";

const facts = (st: State, retryIn: number | null): Facts => ({
    phase: st.link.phase, country: st.country, reason: st.link.reason, onBackup: st.link.onBackup,
    proxy: st.proxies.find((p) => p.id === st.active)?.name ?? "",
    protect: st.guard.protect, released: st.guard.released, frozen: st.guard.frozen.map((f) => f.name), retryIn,
});

/** Только эта строка перерисовывается раз в секунду, и только пока назначена следующая попытка. */
function Counting({ st, at }: { st: State; at: number }) {
    const left = useClock(() => Math.max(0, Math.ceil((at - Date.now()) / 1000)));
    const text = explain(facts(st, left));
    return <p className="said-sub" title={text}>{text}</p>;
}

function Sentence({ st }: { st: State }) {
    if (st.link.phase === "reconnecting" && st.link.nextTryAt) return <Counting st={st} at={st.link.nextTryAt} />;
    const text = explain(facts(st, null));
    return <p className="said-sub" title={text}>{text}</p>;
}

type Props = {
    st: State; l: Layout; stations: Station[];
    /** Без слова состояния и фразы: там, где о состоянии уже сказано рядом. */
    quiet?: boolean;
    copy?: boolean;
};

export function Labels({ st, l, stations, quiet, copy }: Props) {
    const word = stateWord(st.link.phase, st.country);
    // длинное название страны не должно лезть на ветки
    const size = Math.min(l.word, Math.floor((l.textMax + 60) / (word.length * 0.8)));
    const under = l.base + l.proxyR + 8;
    return (
        <div className="labels" aria-hidden={copy || undefined}>
            {!quiet && (
                <div className="said" style={{ left: l.pad, top: l.wordTop, width: l.textMax }}>
                    <h1 style={{ fontSize: size }} role={copy ? undefined : "status"}>{word}</h1>
                    <Sentence st={st} />
                </div>
            )}
            <span className="spot-name" style={{ left: l.pcX, top: under }}>Компьютер</span>
            <span className="spot-name" style={{ left: l.swX, top: under }}>AIRoute {st.on ? "включён" : "выключен"}</span>
            <span className="spot-name" style={{ left: l.proxyX, top: under }}>{proxyLabel(st.link.phase, countryName(st.country))}</span>
            <div aria-hidden>
                {l.labelW > 0 && stations.map((s, i) => (
                    <span className="st-label" key={s.id} style={{ left: l.tileX + l.tile + 14, top: l.branches[i].y, width: l.labelW }}>
                        <b title={s.name}>{s.name}</b>
                        <small title={s.id === "rest" ? listText(s.domains.slice(0, 12)) : undefined}>{s.status}</small>
                    </span>
                ))}
            </div>
        </div>
    );
}

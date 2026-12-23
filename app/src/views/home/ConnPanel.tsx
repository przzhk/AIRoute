import { Flag } from "../../components/Flag";
import { LatencyChart } from "../../components/LatencyChart";
import type { CheckItem, ProxyView, State } from "../../ipc/types";
import { countryName } from "../../lib/format";
import { useLatency } from "../../store/latency";
import { CheckResult } from "./CheckResult";
import { Readings } from "./Readings";
import type { useSpeed } from "./useSpeed";

type Props = {
    st: State;
    active: ProxyView;
    checks: CheckItem[] | null;
    checking: boolean;
    checkedAt: number | null;
    onCheck: () => void;
    onDetails: () => void;
    speed: ReturnType<typeof useSpeed>;
};

/** Связь: страна, проверка, задержка и её график. Замеры перерисовывают только эту панель. */
export function ConnPanel({ st, active, checks, checking, checkedAt, onCheck, onDetails, speed }: Props) {
    const points = useLatency();
    return (
        <section className="panel conn">
            <header>
                <Flag code={st.country} />
                <div className="grow">
                    <h2>{countryName(st.country) || active.name}</h2>
                    <p>{active.scheme.toUpperCase()}{st.ip ? <>, <span className="mono">{st.ip}</span></> : ", IP появится после проверки"}</p>
                </div>
                <button className="btn" onClick={onCheck} disabled={checking}>{checking ? <><span className="spin" />Проверяю</> : "Проверить"}</button>
            </header>
            {checks && !checking && <CheckResult checks={checks} checkedAt={checkedAt} onOpen={onDetails} />}
            <Readings points={points} speed={speed} />
            <div className="plotbox"><LatencyChart points={points} /></div>
        </section>
    );
}

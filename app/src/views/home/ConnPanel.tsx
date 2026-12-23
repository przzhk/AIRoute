// Связь: страна, адрес, задержка с графиком, проверка и скорость. Замеры перерисовывают только эту панель.
import { Button } from "../../components/Button";
import { LatencyChart } from "../../components/LatencyChart";
import { Uptime } from "../../components/Uptime";
import type { CheckItem, ProxyView, State } from "../../ipc/types";
import { countryName, fmtSpeed, quality } from "../../lib/format";
import { useLatency } from "../../store/latency";
import { CheckResult } from "./CheckResult";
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

export function ConnPanel({ st, active, checks, checking, checkedAt, onCheck, onDetails, speed }: Props) {
    const points = useLatency();
    const last = points.length ? points[points.length - 1][1] : undefined;
    const answered = points.map((p) => p[1]).filter((v): v is number => v != null);
    const avg = answered.length ? Math.round(answered.reduce((a, b) => a + b, 0) / answered.length) : null;
    const [cls, verdict] = quality(last);
    const country = countryName(st.country);

    return (
        <section className="panel conn">
            <header>
                <div className="grow">
                    <h2>Соединение</h2>
                    <p title={`${active.name}, ${active.scheme.toUpperCase()}`}>{country && country !== active.name ? `${country}, ${active.name}` : active.name}</p>
                </div>
                <Button size="s" busy={checking} onClick={onCheck}>Проверить</Button>
            </header>

            <div className="conn-now">
                <b>{last != null ? `${last} мс` : "— мс"}</b>
                <span className={`st ${cls}`}>{verdict}</span>
                <span className={`grow ${st.ip ? "mono" : ""}`}>{st.ip || "IP появится после проверки"}</span>
            </div>

            <div className="plotbox"><LatencyChart points={points} /></div>

            <footer>
                {checks && !checking ? <CheckResult checks={checks} checkedAt={checkedAt} onOpen={onDetails} />
                    : st.link.phase === "online" && st.onSince ? <Uptime since={st.onSince} />
                    : <span className="uptime">{avg != null ? `В среднем ${avg} мс` : "Замеров пока нет"}</span>}
                <span className="grow" />
                <span className="speed">
                    {speed.speed != null && !speed.speeding && <>{fmtSpeed(speed.speed)} Мбит/с</>}
                    <button type="button" className="link" onClick={speed.measure} disabled={speed.speeding}>
                        {speed.speeding ? "Измеряю скорость…" : speed.speed != null ? "Ещё раз" : "Измерить скорость"}
                    </button>
                </span>
            </footer>
        </section>
    );
}

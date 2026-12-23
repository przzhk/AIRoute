// Связь: страна, адрес, задержка с графиком, проверка и скорость. Замеры перерисовывают только эту панель.
import { Button } from "../../components/Button";
import { LatencyChart } from "../../components/LatencyChart";
import { Uptime } from "../../components/Uptime";
import type { CheckItem, LinkPhase, ProxyView, State } from "../../ipc/types";
import { countryName, fmtSpeed, quality } from "../../lib/format";
import { visibleLatency } from "../../lib/latency";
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

/** Что сказать вместо числа, пока пользоваться связью нельзя. */
const NO_LINK: Partial<Record<LinkPhase, string>> = {
    off: "Выключено", starting: "Проверяю", checking: "Проверяю", reconnecting: "Нет связи", offline: "Нет связи", blocked: "Сервисы закрыты",
};

export function ConnPanel({ st, active, checks, checking, checkedAt, onCheck, onDetails, speed }: Props) {
    const phase = st.link.phase;
    const live = phase === "online";
    const { shown, after } = visibleLatency(useLatency(), phase, st.link.since, Date.now());
    const last = shown.length ? shown[shown.length - 1][1] : undefined;
    const answered = shown.map((p) => p[1]).filter((v): v is number => v != null);
    const avg = answered.length ? Math.round(answered.reduce((a, b) => a + b, 0) / answered.length) : null;
    const [cls, verdict] = quality(last);
    // страна выхода есть, только когда прокси действительно куда-то вышел
    const country = live || phase === "blocked" ? countryName(st.country) : "";
    const exit = country ? `Выход: ${country} · прокси «${active.name}»` : `Прокси «${active.name}»`;
    const failed = !!checks?.some((c) => c.status === "fail");

    return (
        <section className="panel conn">
            <header>
                <div className="grow">
                    <h2>Соединение</h2>
                    <p title={`${exit}, ${active.scheme.toUpperCase()}`}>{exit}</p>
                </div>
                <Button size="s" busy={checking} onClick={onCheck}>Проверить</Button>
            </header>

            <div className="conn-now">
                {live ? <><b>{last != null ? `${last} мс` : "— мс"}</b><span className={`st ${cls}`}>{verdict}</span></>
                    : <b className="conn-off">{NO_LINK[phase]}</b>}
                <span className={`grow ${st.ip ? "mono" : ""}`}>{live || phase === "blocked" ? st.ip || "IP появится после проверки" : ""}</span>
            </div>

            <div className="plotbox">
                <LatencyChart points={shown} after={after} live={live} empty={phase === "off" ? "Замеры появятся после включения" : "Замеров пока нет"} />
            </div>

            <footer>
                {checks && !checking && (live || failed) ? <CheckResult checks={checks} checkedAt={checkedAt} onOpen={onDetails} />
                    : live && st.onSince ? <Uptime since={st.onSince} />
                    : live && avg != null ? <span className="uptime">В среднем {avg} мс</span> : null}
                <span className="grow" />
                {live && (
                    <span className="speed">
                        {speed.speed != null && !speed.speeding && <>{fmtSpeed(speed.speed)} Мбит/с</>}
                        <button type="button" className="link" onClick={speed.measure} disabled={speed.speeding}>
                            {speed.speeding ? "Измеряю скорость…" : speed.speed != null ? "Ещё раз" : "Измерить скорость"}
                        </button>
                    </span>
                )}
            </footer>
        </section>
    );
}

import type { LatencyPoint } from "../../ipc/types";
import { fmtSpeed, quality } from "../../lib/format";
import type { useSpeed } from "./useSpeed";

/** Задержка сейчас и в среднем, скорость по кнопке. */
export function Readings({ points, speed }: { points: LatencyPoint[]; speed: ReturnType<typeof useSpeed> }) {
    const last = points.length ? points[points.length - 1][1] : undefined;
    const answered = points.map((p) => p[1]).filter((v): v is number => v != null);
    const avg = answered.length ? Math.round(answered.reduce((a, b) => a + b, 0) / answered.length) : null;
    const [cls, text] = quality(last);
    return (
        <dl className="reads">
            <div><dt>Задержка</dt><dd>{last != null && <><b>{last}</b> мс</>}<span className={`st ${cls}`}>{text}</span></dd></div>
            <div><dt>В среднем</dt><dd>{avg != null ? <><b>{avg}</b> мс</> : <span className="st">пока нет</span>}</dd></div>
            <div>
                <dt>Скорость</dt>
                <dd>
                    {speed.speed != null && !speed.speeding && <><b>{fmtSpeed(speed.speed)}</b> Мбит/с</>}
                    <button className="link" onClick={speed.measure} disabled={speed.speeding}>{speed.speeding ? "Измеряю…" : speed.speed != null ? "Ещё раз" : "Измерить"}</button>
                </dd>
            </div>
        </dl>
    );
}

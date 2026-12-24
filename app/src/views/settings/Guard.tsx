import { NumberField } from "../../components/NumberField";
import { Panel } from "../../components/Panel";
import { Row } from "../../components/Row";
import { Seg } from "../../components/Seg";
import { Switch } from "../../components/Switch";
import type { State } from "../../ipc/types";
import { setOption } from "../../lib/run";

const EVERY: [number, string][] = [[0, "Выкл"], [3, "3 мин"], [5, "5 мин"], [10, "10 мин"], [30, "30 мин"], [60, "1 час"]];

/** Готовые промежутки и своё значение: от минуты до суток. */
function CheckEvery({ minutes }: { minutes: number }) {
    const preset = EVERY.some(([v]) => v === minutes);
    return (
        <div className="row every">
            <div className="grow">
                <span className="t">Как часто проверять прокси</span>
                <span className="d">Связь и страну выхода. После смены сети или сна проверка идёт всегда.</span>
            </div>
            <div className="every-pick">
                <Seg label="Как часто проверять прокси" value={minutes} options={EVERY} onChange={(v) => setOption("autoCheckMin", v)} />
                <NumberField label="Свой промежуток в минутах" value={preset ? null : minutes} min={1} max={1440} suffix="мин" placeholder="своё"
                    invalidText="Введите число от 1 до 1440." onCommit={(v) => setOption("autoCheckMin", v)} />
            </div>
        </div>
    );
}

export function Guard({ st }: { st: State }) {
    const { protect, freeze } = st.guard;
    return (
        <Panel>
            <Row title="Защита от утечки" desc={(
                <>
                    Пока прокси не работает или выходит в закрытой стране, сервисы ИИ не выходят в сеть через ваш обычный адрес.
                    {!protect && <span className="warn"> Сейчас выключена: при обрыве связи они могут пойти напрямую.</span>}
                </>
            )}>
                <Switch label="Защита от утечки" on={protect} onChange={(v) => setOption("protect", v)} />
            </Row>
            <Row title="Замораживать программы без связи" desc={(
                <>
                    Claude, ChatGPT и другие программы ИИ замирают и продолжают с того же места, когда прокси вернётся. Браузеры не трогаются.
                    {!protect && " Работает только вместе с защитой."}
                </>
            )}>
                <Switch label="Замораживать программы без связи" on={protect && freeze} disabled={!protect} onChange={(v) => setOption("freeze", v)} />
            </Row>
            <CheckEvery minutes={st.autoCheckMin} />
        </Panel>
    );
}

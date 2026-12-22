// Настройки, которые есть и в мастере первой настройки, и на вкладке «Настройки». Порядок строк там разный.
import type { Theme } from "../ipc/types";
import { setOption } from "../lib/run";
import { Row } from "./Row";
import { Seg } from "./Seg";
import { Switch } from "./Switch";

export const AutostartRow = ({ on }: { on: boolean }) => (
    <Row title="Запускать вместе с Windows" desc="Откроется в трее, без окна">
        <Switch label="Запускать вместе с Windows" on={on} onChange={(v) => setOption("autostart", v)} />
    </Row>
);

export const NotifyRow = ({ on }: { on: boolean }) => (
    <Row title="Уведомления" desc="Когда прокси пропал, вернулся или сменилась страна">
        <Switch label="Уведомления" on={on} onChange={(v) => setOption("notify", v)} />
    </Row>
);

export const ThemeRow = ({ theme }: { theme: Theme }) => (
    <Row title="Тема">
        <Seg label="Тема" value={theme} options={[["system", "Как в Windows"], ["light", "Светлая"], ["dark", "Тёмная"]]} onChange={(v) => setOption("theme", v)} />
    </Row>
);

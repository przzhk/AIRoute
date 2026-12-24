import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { Button } from "../components/Button";
import { Panel } from "../components/Panel";
import { AutostartRow, NotifyRow, ThemeRow } from "../components/PrefRows";
import { Row } from "../components/Row";
import { api } from "../ipc/api";
import type { State } from "../ipc/types";
import { announce, run } from "../lib/run";
import { Guard } from "./settings/Guard";
import { Updates } from "./settings/Updates";

const JSON_FILE = [{ name: "JSON", extensions: ["json"] }];

function Transfer() {
    const [withPasswords, setWithPasswords] = useState(false);
    const exportFile = async () => {
        const path = await save({ defaultPath: "airoute-settings.json", filters: JSON_FILE });
        if (path) announce(api.exportSettings(path, withPasswords));
    };
    const importFile = async () => {
        const path = await open({ multiple: false, filters: JSON_FILE });
        if (typeof path === "string") run(api.importSettings(path));
    };
    return (
        <Panel>
            <div className="row">
                <div className="grow"><span className="t">Файл настроек</span>
                    <label className="check"><input type="checkbox" checked={withPasswords} onChange={(e) => setWithPasswords(e.target.checked)} />
                        Сохранить вместе с паролями (в файле они будут открытым текстом)</label></div>
                <Button onClick={importFile}>Загрузить</Button><Button onClick={exportFile}>Сохранить</Button>
            </div>
        </Panel>
    );
}

function Maintenance({ relayPort }: { relayPort: number }) {
    const turnOff = async () => {
        if (await ask("Выключить прокси для всех программ и вернуть прежние настройки Windows?", { title: "AIRoute", kind: "warning" })) run(api.turnOff());
    };
    return (
        <Panel>
            <Row title="Журнал и файлы программы" desc={<>Локальный адрес: <span className="mono">127.0.0.1:{relayPort}</span></>}>
                <Button onClick={() => api.openLog()}>Журнал</Button><Button onClick={() => api.openDir()}>Папка настроек</Button>
            </Row>
            <Row title="Вернуть Windows как было" desc="Отключит прокси у всех программ и восстановит прежние настройки">
                <Button variant="danger" onClick={turnOff}>Выключить всё</Button>
            </Row>
        </Panel>
    );
}

export default function Settings({ st, openSetup }: { st: State; openSetup: () => void }) {
    return (
        <main className="page settings">
            <header className="ph"><div><h1>Настройки</h1></div></header>

            <h2 className="sec first">Вид и запуск</h2>
            <Panel>
                <ThemeRow theme={st.theme} />
                <AutostartRow on={st.autostart} />
                <NotifyRow on={st.notify} />
                <Row title="Быстрая настройка" desc="Прокси, программы и включение по шагам"><Button onClick={openSetup}>Пройти заново</Button></Row>
            </Panel>

            <h2 className="sec">Защита и проверки</h2>
            <Guard st={st} />

            <h2 className="sec">Обновления</h2>
            <Updates st={st} />

            <h2 className="sec">Перенос на другой компьютер</h2>
            <Transfer />

            <h2 className="sec">Обслуживание</h2>
            <Maintenance relayPort={st.relayPort} />
        </main>
    );
}

import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { AutostartRow, NotifyRow, ThemeRow } from "../components/PrefRows";
import { Row } from "../components/Row";
import { Seg } from "../components/Seg";
import { api } from "../ipc/api";
import type { State } from "../ipc/types";
import { announce, installUpdate, run, setOption, toastError } from "../lib/run";
import { useUpdate } from "../store/update";

const JSON_FILE = [{ name: "JSON", extensions: ["json"] }];

/** Что показывает строка «Новые версии» после кнопки «Проверить». */
type UpdateLook = { step: "idle" } | { step: "checking" } | { step: "done"; version: string | undefined; available: boolean };

function updateTitle(look: UpdateLook) {
    if (look.step === "idle") return "Новые версии";
    if (look.step === "checking") return "Проверяю…";
    return look.available ? `Есть версия ${look.version}` : "У вас последняя версия";
}

function Updates() {
    const found = useUpdate().found;
    const [look, setLook] = useState<UpdateLook>({ step: "idle" });
    // программа могла найти версию сама, ещё до открытия этой страницы
    const shown: UpdateLook = look.step === "idle" && found ? { step: "done", version: found.version, available: true } : look;

    const check = async () => {
        setLook({ step: "checking" });
        try {
            const r = await api.checkUpdate();
            setLook({ step: "done", version: r.version, available: r.available });
        } catch (e) {
            setLook({ step: "idle" });
            toastError(e);
        }
    };

    return (
        <section className="panel rows">
            <Row title={updateTitle(shown)} desc="AIRoute берёт новые версии с GitHub. Файлы без подписи автора не установятся">
                {shown.step === "done" && shown.available && <button className="btn primary" onClick={() => installUpdate()}>Установить</button>}
                <button className="btn" disabled={look.step === "checking"} onClick={check}>Проверить</button>
            </Row>
        </section>
    );
}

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
        <section className="panel rows">
            <div className="row">
                <div className="grow"><div className="t">Файл настроек</div>
                    <label className="check"><input type="checkbox" checked={withPasswords} onChange={(e) => setWithPasswords(e.target.checked)} />
                        Сохранить вместе с паролями (в файле они будут открытым текстом)</label></div>
                <button className="btn" onClick={importFile}>Загрузить</button><button className="btn" onClick={exportFile}>Сохранить</button>
            </div>
        </section>
    );
}

function Maintenance({ relayPort }: { relayPort: number }) {
    const turnOff = async () => {
        if (await ask("Выключить прокси для всех программ и вернуть прежние настройки Windows?", { title: "AIRoute", kind: "warning" })) run(api.turnOff());
    };
    return (
        <section className="panel rows">
            <Row title="Журнал и файлы программы" desc={<>Локальный адрес: <span className="mono">127.0.0.1:{relayPort}</span></>}>
                <button className="btn" onClick={() => api.openLog()}>Журнал</button><button className="btn" onClick={() => api.openDir()}>Папка настроек</button>
            </Row>
            <Row title="Вернуть Windows как было" desc="Отключит прокси у всех программ и восстановит прежние настройки">
                <button className="btn danger" onClick={turnOff}>Выключить всё</button>
            </Row>
        </section>
    );
}

export default function Settings({ st, openSetup }: { st: State; openSetup: () => void }) {
    return (
        <main className="page">
            <header className="ph"><div><h1>Настройки</h1><p>AIRoute {st.version}</p></div></header>

            <section className="panel rows">
                <ThemeRow theme={st.theme} />
                <AutostartRow on={st.autostart} />
                <NotifyRow on={st.notify} />
                <Row title="Автоматическая проверка прокси" desc="Проверяет связь и страну IP">
                    <Seg label="Как часто проверять прокси" value={st.autoCheckMin} options={[[0, "Выкл"], [5, "5 мин"], [10, "10 мин"], [30, "30 мин"], [60, "Час"]]}
                        onChange={(v) => setOption("autoCheckMin", v)} />
                </Row>
                <Row title="Быстрая настройка" desc="Прокси, программы и включение по шагам"><button className="btn" onClick={openSetup}>Пройти заново</button></Row>
            </section>

            <h2 className="sec">Обновления</h2>
            <Updates />

            <h2 className="sec">Перенос на другой компьютер</h2>
            <Transfer />

            <h2 className="sec">Обслуживание</h2>
            <Maintenance relayPort={st.relayPort} />
        </main>
    );
}

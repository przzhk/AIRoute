import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { AutostartRow, NotifyRow, ThemeRow } from "../components/PrefRows";
import { Row } from "../components/Row";
import { Seg } from "../components/Seg";
import { api } from "../ipc/api";
import type { State } from "../ipc/types";
import { announce, installUpdate, run, setOption, toastError } from "../lib/run";
import { publish } from "../store/appState";

const JSON_FILE = [{ name: "JSON", extensions: ["json"] }];

/** Что показывает строка «Новые версии» после кнопки «Проверить». */
type UpdateLook = { step: "idle" } | { step: "checking" } | { step: "done"; version: string | undefined; available: boolean; fallback: boolean };

function updateTitle(look: UpdateLook) {
    if (look.step === "idle") return "Новые версии";
    if (look.step === "checking") return "Проверяю…";
    return look.available ? `Есть версия ${look.version}` : "У вас последняя версия";
}

function Updates({ saved }: { saved: string }) {
    const [url, setUrl] = useState(saved);
    const [look, setLook] = useState<UpdateLook>({ step: "idle" });
    const done = look.step === "done" ? look : null;
    const busy = look.step === "checking";

    const check = async (address: string) => {
        setLook({ step: "checking" });
        try {
            // сначала сохранить адрес: проверка идёт по сохранённому
            if (address !== saved) publish((await api.setUpdateUrl(address)).state);
            setUrl(address);
            const r = await api.checkUpdate();
            setLook({ step: "done", version: r.version, available: r.available, fallback: r.fallback });
        } catch (e) {
            setLook({ step: "idle" });
            toastError(e);
        }
    };

    return (
        <section className="panel rows">
            <Row title={updateTitle(look)} desc={done?.fallback
                ? "Ваш адрес обновлений не подошёл, поэтому проверили на GitHub"
                : "AIRoute сама ищет их на GitHub при запуске и раз в 6 часов. Файлы без подписи автора не установятся"}>
                {done?.fallback && <button className="btn" disabled={busy} onClick={() => check("")}>Убрать адрес</button>}
                {done?.available && <button className="btn primary" onClick={() => installUpdate()}>Установить</button>}
                <button className="btn" disabled={busy} onClick={() => check(url.trim())}>Проверить</button>
            </Row>
            <details className="row more"><summary>Другой источник обновлений</summary>
                <input className="input mono" aria-label="Адрес обновлений" value={url} onChange={(e) => setUrl(e.target.value)}
                    placeholder="Пусто: релизы AIRoute на GitHub" spellCheck={false} /></details>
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
            <Updates saved={st.updateUrl} />

            <h2 className="sec">Перенос на другой компьютер</h2>
            <Transfer />

            <h2 className="sec">Обслуживание</h2>
            <Maintenance relayPort={st.relayPort} />
        </main>
    );
}

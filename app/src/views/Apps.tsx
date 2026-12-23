import { useState } from "react";
import { AppIcon } from "../components/AppIcon";
import { I, Ico } from "../components/Ico";
import { Row } from "../components/Row";
import { Switch } from "../components/Switch";
import { toast } from "../components/toast";
import { api } from "../ipc/api";
import type { AppView, State } from "../ipc/types";
import { appStatus, isInstalled, isRouted, ROUTE } from "../lib/routing";
import { announce, setOption } from "../lib/run";
import { refreshApps, useAppIcons, useInstalled } from "../store/native";

function ProgramRows({ st }: { st: State }) {
    const icons = useAppIcons();
    const installed = useInstalled();
    const [busy, setBusy] = useState<string | null>(null);
    const start = async (a: AppView) => {
        setBusy(a.id);
        // программа появляется в списке процессов не сразу
        if (await announce(a.running ? api.restartApp(a.id) : api.launchApp(a.id))) setTimeout(refreshApps, 5000);
        setBusy(null);
    };

    return (
        <section className="panel rows">
            {st.apps.map((a) => {
                const [cls, label] = appStatus(a, installed);
                const here = isInstalled(a, installed);
                return (
                    <Row key={a.id} className={`app ${here ? "" : "idle"}`} lead={<AppIcon id={a.id} icon={icons[a.id]} size={44} />} title={a.name}
                        desc={<><span className={`st ${cls}`}>{label}</span>{a.id === "chatgpt" && ", Codex внутри этой программы"}</>}>
                        {here && (
                            <button className="btn" disabled={busy === a.id} onClick={() => start(a)}>
                                {busy === a.id && <span className="spin" />}{a.running ? "Перезапустить" : "Запустить"}
                            </button>
                        )}
                        <Switch label={`${a.name} через прокси`} on={isRouted(st, ROUTE[a.id])} onChange={(v) => setOption(ROUTE[a.id], v)} />
                    </Row>
                );
            })}
        </section>
    );
}

/** Что именно настраивается в системе и программах, чтобы они шли через прокси. */
function Connections({ st }: { st: State }) {
    const codexMissing = st.codexCLI && !st.codexInstalled;
    return (
        <section className="panel rows">
            <Row title="Автонастройка прокси Windows" desc="Основной способ. Программы и браузеры подхватывают её сами">
                <Switch label="Автонастройка прокси Windows" on={st.on} onChange={(v) => setOption("systemPAC", v)} />
            </Row>
            <Row title="Claude Code в терминале" desc={<>Прокси запишется в <code>.claude\settings.json</code>, прежний файл сохранится</>}>
                <Switch label="Claude Code в терминале" on={st.claudeCode} onChange={(v) => setOption("claudeCode", v)} />
            </Row>
            <Row title="Codex CLI в терминале" desc={codexMissing
                ? <span className="warn">Codex CLI не установлен: <code>npm i -g @openai/codex</code></span>
                : <>Команда <code>codex</code> пойдёт через прокси, откройте терминал заново. Пока ChatGPT идёт через прокси, она идёт так и без переключателя</>}>
                <Switch label="Codex CLI в терминале" on={st.codexCLI} onChange={(v) => setOption("codexCLI", v)} />
            </Row>
            <Row title="Настройки Antigravity IDE" desc={st.antigravityInstalled || st.antigravity
                ? <>Для редактора: прокси запишется в <code>http.proxy</code>, он нужен для входа и агента</>
                : "Редактор Antigravity IDE не найден на этом компьютере"}>
                <Switch label="Настройки Antigravity IDE" on={st.antigravity} disabled={!st.antigravityInstalled && !st.antigravity} onChange={(v) => setOption("antigravity", v)} />
            </Row>
            <Row title="Переменные HTTP_PROXY и HTTPS_PROXY" desc="Для Antigravity 2, Ollama и других программ без автонастройки. Весь их трафик пойдёт через прокси">
                <Switch label="Переменные HTTP_PROXY и HTTPS_PROXY" on={st.envVars} onChange={(v) => setOption("envVars", v)} />
            </Row>
        </section>
    );
}

export default function Apps({ st }: { st: State }) {
    return (
        <main className="page">
            <header className="ph">
                <div><h1>Программы</h1><p>Выберите, что пускать через прокси. Если программа уже открыта, перезапустите её после изменения.</p></div>
                <button className="btn" onClick={() => refreshApps().then(() => toast("Список программ обновлён"))}><Ico d={I.refresh} />Обновить</button>
            </header>
            <ProgramRows st={st} />

            <h2 className="sec">Способы подключения</h2>
            <Connections st={st} />
        </main>
    );
}

import { useEffect, useMemo, useRef, useState } from "react";
import { Button } from "../components/Button";
import { I, Ico } from "../components/Ico";
import { Panel } from "../components/Panel";
import { Row } from "../components/Row";
import { Switch } from "../components/Switch";
import { toast } from "../components/toast";
import type { State } from "../ipc/types";
import { isInstalled, isRouted } from "../lib/routing";
import { setOption } from "../lib/run";
import { TOOL_NAME, TOOL_OF } from "../lib/tools";
import { takeWantedApp } from "../lib/wantedApp";
import { splitAddresses, splitTraffic } from "../lib/listTraffic";
import { shortList, verdict } from "../lib/verdict";
import { useInstalls, type Job } from "../store/installs";
import { refreshApps, useAppIcons, useInstalled } from "../store/native";
import { useStats } from "../store/stats";
import { programDests, serviceDests, type Dest } from "./programs/dests";
import { DestRow } from "./programs/DestRow";
import { AntigravityIde, Desktop } from "./programs/ProgramDetails";
import { RouteProbe } from "./programs/RouteProbe";
import { ToolBlock } from "./programs/ToolBlock";
import { Addresses, OwnAddresses, SiteTable } from "./Sites";
import { TrafficPanel } from "./TrafficPanel";

const OWN = "own";

/** Одна фраза о том, что идёт через прокси, а что нет. */
function summary(st: State, dests: Dest[], own: number) {
    const names = dests.filter((d) => isRouted(st, d.option)).map((d) => d.name);
    if (own) names.push("ваши адреса");
    if (!names.length) return "Ничего не выбрано: всё идёт напрямую.";
    const list = shortList(names, 4);
    if (!st.on) return `AIRoute выключен, всё идёт напрямую. После включения через прокси пойдут ${list}.`;
    const extra = st.envVars ? " Программы, которые читают HTTP_PROXY, тоже идут через прокси." : " Остальное идёт напрямую.";
    if (st.link.phase === "online") return `Через прокси: ${list}.${extra}`;
    return st.guard.protect
        ? `Связи с прокси сейчас нет. ${list} не выйдут в сеть напрямую, пока она не вернётся.`
        : `Связи с прокси сейчас нет, а защита от утечки выключена. Выбрано: ${list}.`;
}

/** Что сказать в свёрнутой строке про инструмент для терминала. */
function toolNote(st: State, id: string, job: (tool: "claudeCode" | "codexCli") => Job | undefined) {
    const tool = TOOL_OF[id as keyof typeof TOOL_OF];
    if (!tool) return null;
    const name = TOOL_NAME[tool];
    const now = job(tool);
    if (now?.error !== undefined) return <span className="bad">{name}: не установился</span>;
    if (now) return `${name}: установка${now.stage === "download" && now.percent !== null ? ` ${Math.round(now.percent)} %` : ""}`;
    return st.tools[tool].installed ? null : `${name} не установлен`;
}

export default function Apps({ st }: { st: State }) {
    const icons = useAppIcons();
    const installed = useInstalled();
    // пришли по станции со схемы: её строка раскрыта и видна
    const [wanted] = useState(takeWantedApp);
    const page = useRef<HTMLElement>(null);
    useEffect(() => {
        const box = page.current;
        const el = wanted && box?.querySelector(wanted === "rest" ? ".sec.services" : ".dest.wanted");
        if (box && el) box.scrollTop += el.getBoundingClientRect().top - box.getBoundingClientRect().top - 48;
    }, []);
    const installs = useInstalls();
    const { stats, reload } = useStats();
    const programs = programDests(st);
    const services = serviceDests(st);
    const own = splitAddresses(st.extraDomains);
    const { by, rest } = useMemo(
        () => splitTraffic(stats?.hosts ?? [], [...programs, ...services].map((d) => ({ key: d.option as string, domains: d.domains })).concat({ key: OWN, domains: own })),
        [stats, st],
    );

    const row = (dest: Dest, compact: boolean) => {
        const chosen = isRouted(st, dest.option);
        const app = dest.app;
        const here = app ? isInstalled(app, installed) : true;
        const frozen = !!app && st.guard.frozen.some((f) => f.id === app.id);
        const v = verdict({ on: st.on, chosen, phase: st.link.phase, frozen, running: app?.running, protect: st.guard.protect });
        const traffic = by.get(dest.option);
        const tool = app ? TOOL_OF[app.id] : undefined;
        const note = !app ? null : [!here ? "программа не установлена" : app.running ? "открыта" : null, toolNote(st, app.id, (t) => installs[t])].filter(Boolean);
        return (
            <DestRow key={dest.option} dest={dest} verdict={v} chosen={chosen} bytes={traffic?.bytes ?? 0} icon={app ? icons[app.id] : undefined}
                size={compact ? 28 : 40} absent={!here} open={!!app && app.id === wanted} note={note?.map((n, i) => <span key={i}> · {n}</span>)}>
                {app && <Desktop app={app} here={here} />}
                {tool && <ToolBlock st={st} tool={tool} program={dest.name} chosen={chosen} />}
                {app?.id === "antigravity" && <AntigravityIde st={st} />}
                {!app && dest.hint && <p className="about">{dest.hint}</p>}
                <Addresses domains={dest.domains} />
                {traffic && <SiteTable hosts={traffic.hosts} />}
            </DestRow>
        );
    };

    const head = (first: string) => (
        <div className="dest-cols" aria-hidden="true"><span>{first}</span><span>Трафик</span><span>Через прокси</span></div>
    );

    return (
        <main className="page programs" ref={page}>
            <header className="ph">
                <div><h1>Программы</h1><p>{summary(st, [...programs, ...services], own.length)}</p></div>
                <Button icon={<Ico d={I.refresh} />} onClick={() => refreshApps().then(() => toast("Список программ обновлён"))}>Обновить список</Button>
            </header>
            <RouteProbe st={st} />

            <Panel aria-label="Программы">
                {head("Программа")}
                {programs.map((d) => row(d, false))}
            </Panel>

            <h2 className="sec services">Остальные сервисы</h2>
            <Panel aria-label="Остальные сервисы" className="compact">
                {head("Сервис")}
                {services.map((d) => row(d, true))}
            </Panel>

            <h2 className="sec">Свои адреса</h2>
            <OwnAddresses saved={st.extraDomains} hosts={by.get(OWN)?.hosts ?? []} />

            <TrafficPanel stats={stats} reload={reload} rest={rest} />

            <Panel className="ways">
                <Row title="Другие способы подключения"
                    desc={st.envVars ? "Включены переменные HTTP_PROXY: через прокси идут и другие программы" : "Для программ, которые не видят настройку прокси Windows"}
                    details={(
                        <Row title="Переменные HTTP_PROXY и HTTPS_PROXY" desc="Для Antigravity 2, Ollama и других программ без автонастройки. Весь их трафик пойдёт через прокси">
                            <Switch label="Переменные HTTP_PROXY и HTTPS_PROXY" on={st.envVars} onChange={(v) => setOption("envVars", v)} />
                        </Row>
                    )} />
            </Panel>
        </main>
    );
}

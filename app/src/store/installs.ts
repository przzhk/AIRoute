// Установка Claude Code и Codex CLI. Живёт вне страниц: человек может уйти в другой раздел,
// а ход и ошибка должны ждать его там, где он нажал «Установить».
import { useSyncExternalStore } from "react";
import { toast } from "../components/toast";
import { api } from "../ipc/api";
import { on } from "../ipc/events";
import type { InstallStage, ToolId } from "../ipc/types";
import { errText } from "../lib/format";
import { quietly } from "../lib/quietly";
import { TOOL_NAME } from "../lib/tools";
import { publish } from "./appState";

export type Job = { stage: InstallStage; percent: number | null; cancelling: boolean; error?: undefined } | { error: string };
type Jobs = Partial<Record<ToolId, Job>>;

let jobs: Jobs = {};
let started = false;
const listeners = new Set<() => void>();
const set = (tool: ToolId, job: Job | undefined) => {
    jobs = { ...jobs, [tool]: job };
    listeners.forEach((f) => f());
};

function listen() {
    if (started) return;
    started = true;
    on("install", ({ tool, stage, percent }) => {
        const job = jobs[tool];
        if (job?.error !== undefined) return;
        set(tool, { stage, percent, cancelling: job?.cancelling ?? false });
    });
}

export async function install(tool: ToolId) {
    listen();
    if (jobs[tool] && jobs[tool]!.error === undefined) return;
    set(tool, { stage: "prepare", percent: null, cancelling: false });
    try {
        await api.installTool(tool);
        // состояние с «установлен» берём до того, как убрать линию: иначе мелькнёт «не установлен»
        await api.state().then(publish, () => {});
        set(tool, undefined);
        toast(`${TOOL_NAME[tool]} установлен и подключён`);
    } catch (e) {
        const text = errText(e);
        set(tool, /отменен/i.test(text) ? undefined : { error: text });
    }
}

export function cancelInstall(tool: ToolId) {
    const job = jobs[tool];
    if (!job || job.error !== undefined) return;
    set(tool, { ...job, cancelling: true });
    quietly(api.cancelInstall(tool), () => {});
}

const subscribe = (listener: () => void) => {
    listeners.add(listener);
    listen();
    return () => { listeners.delete(listener); };
};

export const useInstalls = () => useSyncExternalStore(subscribe, () => jobs);

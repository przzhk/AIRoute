import { api } from "../ipc/api";
import type { Options, Result } from "../ipc/types";
import { toast } from "../components/toast";
import { publish } from "../store/appState";
import { errText } from "./format";

export const toastError = (e: unknown) => toast(errText(e), "err");

/** Выполнить действие, обновить состояние и показать сообщения. Ошибку показывает сам и возвращает null. */
export async function run(action: Promise<Result>): Promise<Result | null> {
    try {
        const r = await action;
        publish(r.state);
        const msgs = (r.msgs ?? []).filter((m) => !/Codex CLI не найден/i.test(m));
        if (msgs.length) toast(msgs, msgs.some((m) => /не удалось|ошибк|не найден|сначала/i.test(m)) ? "err" : "ok");
        return r;
    } catch (e) {
        toastError(e);
        return null;
    }
}

export const setOption = <N extends keyof Options>(name: N, value: Options[N]) => { run(api.set(name, value)); };

/** Действие, которое отвечает фразой для человека: показать её или ошибку. true, если получилось. */
export async function announce(action: Promise<string>) {
    try {
        toast(await action);
        return true;
    } catch (e) {
        toastError(e);
        return false;
    }
}

/** Скачать и установить обновление. При удаче программа перезапустится сама. */
export function installUpdate(failed?: () => void) {
    api.installUpdate().catch((e) => {
        failed?.();
        toastError(e);
    });
}

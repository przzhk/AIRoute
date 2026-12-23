// Claude Code и Codex CLI: что про них сказать и можно ли сейчас ставить. Без DOM: проверяется тестами.
import type { AppId, InstallStage, LinkPhase, Tool, ToolId } from "../ipc/types";
import type { Verdict } from "./verdict.ts";

export const STAGE: Record<InstallStage, string> = {
    prepare: "Готовим установку",
    download: "Скачиваем",
    install: "Устанавливаем",
    connect: "Подключаем к прокси",
};

/** Почему сейчас ставить нельзя; null — можно. Загрузка идёт только через проверенную связь. */
export function installBlock(on: boolean, phase: LinkPhase): string | null {
    if (!on || phase === "off") return "Чтобы установить, включите AIRoute: загрузка идёт через прокси.";
    if (phase === "starting" || phase === "checking") return "Установить можно, когда проверим связь с прокси.";
    if (phase !== "online") return "Чтобы установить, дождитесь связи с прокси.";
    return null;
}

/** Что сейчас с инструментом, который уже установлен. */
export function toolVerdict(tool: Tool, on: boolean, chosen: boolean, program: string): Verdict {
    if (tool.connected && tool.running) return { tone: "warn", word: "Открыт сейчас", why: "Закройте его и откройте заново, чтобы он пошёл через прокси." };
    if (tool.connected) return { tone: "good", word: "Подключён", why: "Идёт через прокси." };
    if (!on) return { tone: "idle", word: "Установлен", why: "Подключится, когда включите AIRoute." };
    if (!chosen) return { tone: "idle", word: "Установлен", why: `Подключится, когда включите переключатель «${program}».` };
    return { tone: "warn", word: "Не подключён", why: `Выключите и снова включите переключатель «${program}».` };
}

export const TOOL_NAME: Record<ToolId, string> = { claudeCode: "Claude Code", codexCli: "Codex CLI" };
/** Инструмент для терминала, который идёт вместе с программой. */
export const TOOL_OF: Partial<Record<AppId, ToolId>> = { claude: "claudeCode", chatgpt: "codexCli" };

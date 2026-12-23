import { Button } from "../../components/Button";
import { ProgressLine } from "../../components/ProgressLine";
import { api } from "../../ipc/api";
import type { State, ToolId } from "../../ipc/types";
import { installBlock, STAGE, TOOL_NAME, toolVerdict } from "../../lib/tools";
import { cancelInstall, install, useInstalls } from "../../store/installs";
import { Block } from "./Block";

type Props = { st: State; tool: ToolId; /** Переключатель, вместе с которым инструмент подключается. */ program: string; chosen: boolean };

/** Claude Code или Codex CLI: подключён, надо открыть заново, не установлен, ставится или не поставился. */
export function ToolBlock({ st, tool, program, chosen }: Props) {
    const job = useInstalls()[tool];
    const state = st.tools[tool];
    const name = TOOL_NAME[tool];
    const title = `${name} в терминале`;

    if (job && job.error === undefined) {
        const percent = job.stage === "download" ? job.percent : null;
        return (
            <Block title={title} action={<Button size="s" disabled={job.cancelling} onClick={() => cancelInstall(tool)}>Отменить</Button>}>
                <p role="status">{job.cancelling ? "Отменяем…" : <>{STAGE[job.stage]}{percent !== null && <span className="num-val">{Math.round(percent)} %</span>}</>}</p>
                <ProgressLine percent={percent} label={`Установка ${name}`} />
            </Block>
        );
    }
    if (job) {
        const blocked = installBlock(st.on, st.link.phase);
        return (
            <Block title={title} action={<Button size="s" disabled={!!blocked} onClick={() => install(tool)}>Попробовать снова</Button>}>
                <p className="bad" role="alert">{job.error}</p>
                <p>{blocked ?? "Проверьте связь и попробуйте ещё раз."} <button type="button" className="link" onClick={() => api.openLog()}>Открыть журнал</button></p>
            </Block>
        );
    }
    if (!state.installed) {
        const blocked = installBlock(st.on, st.link.phase);
        return (
            <Block title={title} action={<Button size="s" disabled={!!blocked} onClick={() => install(tool)}>Установить</Button>}>
                <p>Не установлен. {blocked ?? "AIRoute скачает его и сразу подключит к прокси."}</p>
            </Block>
        );
    }
    const v = toolVerdict(state, st.on, chosen, program);
    return (
        <Block title={title}>
            <p><span className={`st st-${v.tone}`}>{v.word}.</span> {v.why}</p>
        </Block>
    );
}

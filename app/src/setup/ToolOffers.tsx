import { Panel } from "../components/Panel";
import type { AppView, State } from "../ipc/types";
import { listText } from "../lib/format";
import { TOOL_NAME, TOOL_OF } from "../lib/tools";
import { useInstalls } from "../store/installs";
import { ToolBlock } from "../views/programs/ToolBlock";

/**
 * Claude Code и Codex CLI для выбранных программ, которых ещё нет: поставить можно, пропустить тоже.
 * Пока связи нет, одна строка о том, что это можно сделать позже.
 */
export function ToolOffers({ st, apps, later }: { st: State; apps: AppView[]; later: string }) {
    const jobs = useInstalls();
    const offers = apps.flatMap((app) => {
        const tool = TOOL_OF[app.id];
        return tool && (!st.tools[tool].installed || jobs[tool]) ? [{ app, tool }] : [];
    });
    if (!offers.length) return null;
    if (st.link.phase !== "online" && !offers.some(({ tool }) => jobs[tool])) {
        const names = offers.map(({ tool }) => TOOL_NAME[tool]);
        return <p className="hint offers-later">Для терминала: {listText(names)} {names.length > 1 ? "не установлены" : "не установлен"}. {later}</p>;
    }
    return (
        <Panel pad className="offers">
            {offers.map(({ app, tool }) => <ToolBlock key={tool} st={st} tool={tool} program={app.name} chosen />)}
        </Panel>
    );
}

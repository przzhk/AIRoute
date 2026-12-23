// Куда можно включать прокси: четыре программы и остальные сервисы. Один список, без повторов.
import type { AppView, Group, RouteOption, State } from "../../ipc/types";
import { otherServices, ROUTE } from "../../lib/routing";

export type Dest = { option: RouteOption; id: string; name: string; hint: string; domains: string[]; app?: AppView };

export function programDests(st: State): Dest[] {
    return st.apps.map((app) => {
        const option = ROUTE[app.id];
        const list: Group[] = option.startsWith("preset:") ? st.presets : st.groups;
        const group = list.find((g) => g.id === option.slice(option.indexOf(":") + 1));
        return { option, id: app.id, name: app.name, hint: group?.hint ?? "", domains: group?.domains ?? [], app };
    });
}

export const serviceDests = (st: State): Dest[] =>
    otherServices(st).map(({ key, id, name, hint, domains }) => ({ option: key, id, name, hint, domains }));

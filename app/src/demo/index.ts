// Подделка программы для обычного браузера: те же команды и события, что у src-tauri.
// Подключается только в режиме разработки (main.tsx). Все состояния открываются адресом, например
// /?demo=reconnecting&theme=light&view=apps&rail=open&update=2.5.1
// Ещё: apps=claude,chatgpt · running= · routed= · tools=claudeCode,codexCli · long=1 · noproxy=1 · setup=1 ·
// released=1 · freeze=0 · protect=0 · backup=1 · relay=1 · checks=warn|fail · live=1 · #mini
// fail=1 (установка не удаётся) · many=1 (60 адресов в группе) · proxies=12 · notraffic=1
import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { LinkPhase, Options, Result, State, ToolId } from "../ipc/types";
import { checks, events, latency, stats } from "./data";
import { APP_IDS, scenario, withPhase } from "./scenario";

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

const NOTES = [
    "## Что нового",
    "- Защита от утечки: без прокси сервисы ИИ не выходят в сеть напрямую",
    "- Программы замирают при обрыве и продолжают с того же места",
    "- Claude Code и Codex CLI ставятся прямо из AIRoute",
    "- Новый вид: схема линий на главной и в мини-окне",
    "- Свой промежуток проверки, от минуты до суток",
    "- Адреса и трафик переехали в «Программы»",
    "- Исправлены значки Grok Build и ChatGPT",
].join("\n");

export function installDemo() {
    const params = new URLSearchParams(location.search);
    const start = scenario(params, Date.now());
    let state: State = start.state;
    const running = new Set(start.running);

    const next = (patch: Partial<State>): State => (state = { ...state, ...patch, revision: state.revision + 1 });
    const send = () => emit("state", state);
    const result = (patch: Partial<State> = {}, msgs: string[] = []): Result => ({ state: next(patch), msgs });
    const phase = (p: LinkPhase) => {
        next(withPhase(state, p, Date.now()));
        send();
    };

    let turn = 0;
    /** Включение, как в программе: сначала «запускается», потом связь. */
    const power = async (on: boolean) => {
        const mine = ++turn;
        next(withPhase(state, on ? "starting" : "off", Date.now()));
        send();
        if (!on) return;
        await wait(900);
        if (mine === turn) phase("online");
    };

    const setOption = (name: keyof Options, value: unknown): Result => {
        if (name === "togglePower") { power(!state.on); return result(); }
        if (name === "systemPAC") { power(!!value); return result(); }
        if (name === "protect" || name === "freeze") {
            next({ guard: { ...state.guard, [name]: value } });
            return result(withPhase(state, state.link.phase, Date.now()));
        }
        if (name.startsWith("group:")) return result({ groupsOn: { ...state.groupsOn, [name.slice(6)]: !!value } });
        if (name.startsWith("preset:")) return result({ presetsOn: { ...state.presetsOn, [name.slice(7)]: !!value } });
        return result({ [name]: value } as Partial<State>);
    };

    const installs = new Map<ToolId, boolean>();
    const install = async (tool: ToolId) => {
        installs.set(tool, false);
        const stage = async (name: string, percent: number | null, ms: number) => {
            if (installs.get(tool)) throw "Установка отменена";
            await emit("install", { tool, stage: name, percent });
            await wait(ms);
        };
        await stage("prepare", null, 700);
        if (params.has("fail")) throw "Не получилось скачать: сервер не ответил.";
        for (let p = 0; p <= 100; p += 10) await stage("download", p, 180);
        await stage("install", null, 1200);
        await stage("connect", null, 500);
        next({ tools: { ...state.tools, [tool]: { installed: true, connected: state.on, running: false } } });
        send();
    };

    const routeOf = (address: string) => {
        const host = address.trim().toLowerCase().replace(/^[a-z]+:\/\//, "").split(/[/?#:]/)[0];
        if (!/^[a-zа-я0-9-]+(\.[a-zа-я0-9-]+)+$/.test(host)) throw "Это не похоже на адрес сайта";
        // как в программе: ответ по спискам (id списка), без учёта главного выключателя и связи
        const list = [...state.groups.filter((g) => state.groupsOn[g.id]), ...state.presets.filter((p) => state.presetsOn[p.id])]
            .find((g) => g.domains.some((d) => host === d || host.endsWith("." + d)));
        const own = state.extraDomains.split("\n").includes(host);
        const tracker = host.startsWith("a.") && !!list;
        return { host, group: list?.id ?? null, route: tracker ? "blocked" : list || own ? "proxy" : "direct" };
    };

    const commands: Record<string, (a: any) => unknown> = {
        get_state: () => state,
        set_option: (a) => setOption(a.name, a.value),
        // без связи замеры кончаются там, где она пропала; при обрыве дальше идут неудачные
        get_latency: () => {
            const now = Date.now(), { phase: p, since } = state.link;
            if (p === "online") return latency(now);
            const lost = p === "reconnecting" || p === "offline";
            return latency(now).flatMap(([ts, ms]): [number, number | null][] => (ts < since ? [[ts, ms]] : lost ? [[ts, null]] : []));
        },
        get_events: () => events(Date.now()),
        get_stats: () => (params.has("notraffic") ? { active: 0, total_up: 0, total_down: 0, hosts: [], log: [] } : stats(Date.now())),
        // настоящих значков в обычном браузере нет; скрипт снимков может подложить свои в window.__icons
        get_app_icons: () => (window as unknown as { __icons?: Record<string, string> }).__icons ?? {},
        get_installed_apps: () => start.installed,
        route_of: (a) => routeOf(a.address),
        run_checks: () => wait(900).then(() => checks(params.get("checks"))),
        run_speed: () => wait(1500).then(() => 48.3),
        ping_proxy: () => wait(300).then(() => 84),
        parse_proxy_cmd: (a) => {
            const m = /^(?:(\w+):\/\/)?(?:[^@]*@)?([^/?#]+)/.exec(a.raw.trim());
            if (!m || !m[2].includes(":")) throw "Не получается разобрать адрес прокси";
            return { scheme: m[1] ?? "socks5", display: m[2] };
        },
        add_proxy: (a) => {
            const id = `p${state.proxies.length + 1}`;
            const proxy = { id, name: a.name || "Новый прокси", scheme: "socks5", display: a.raw.split("@").pop(), active: !state.active };
            return result({ proxies: [...state.proxies, proxy], active: state.active ?? id });
        },
        update_proxy: (a) => result({ proxies: state.proxies.map((p) => (p.id === a.id ? { ...p, name: a.name || p.name } : p)) }),
        remove_proxy: (a) => {
            const proxies = state.proxies.filter((p) => p.id !== a.id);
            const active = state.active === a.id ? proxies[0]?.id ?? null : state.active;
            return result({ active, proxies: proxies.map((p) => ({ ...p, active: p.id === active })) });
        },
        set_active: (a) => result({ active: a.id, proxies: state.proxies.map((p) => ({ ...p, active: p.id === a.id })) }),
        move_proxy: (a) => {
            const proxies = [...state.proxies];
            const i = proxies.findIndex((p) => p.id === a.id), j = i + (a.up ? -1 : 1);
            if (proxies[j]) [proxies[i], proxies[j]] = [proxies[j], proxies[i]];
            return result({ proxies });
        },
        set_extra_domains: (a) => {
            const all = String(a.text).split(/[\s,;]+/).filter(Boolean);
            const good = all.filter((x) => x.includes("."));
            const bad = all.filter((x) => !x.includes("."));
            return result({ extraDomains: good.join("\n") }, bad.length ? [`Пропустил, не похоже на адрес: ${bad.join(", ")}`] : []);
        },
        turn_off: () => { power(false); return result(); },
        retry_link: () => { phase("checking"); wait(1200).then(() => phase("online")); },
        close_apps: (a) => {
            const ids = (a as { ids: string[] }).ids;
            state = { ...state, apps: state.apps.map((x) => (ids.includes(x.id) ? { ...x, running: false } : x)) };
            send();
            return "Программы закрыты";
        },
        release_frozen: () => result({ guard: { ...state.guard, released: true, frozen: [] } }),
        install_tool: (a) => install(a.tool),
        cancel_install: (a) => { installs.set(a.tool, true); },
        check_update: () => wait(700).then(() => {
            if (params.get("updatefail") === "check") throw "Не получилось связаться с GitHub. Проверьте интернет и прокси.";
            next({ lastUpdateCheck: Date.now() });
            send();
            const version = params.get("update");
            return version ? { available: true, version, notes: NOTES } : { available: false };
        }),
        install_update: async () => {
            for (let p = 0; p <= 100; p += 5) {
                // nosize=1: сервер не назвал размер; updatefail=install: обрыв на середине
                await emit("update_progress", { percent: params.has("nosize") ? null : p });
                await wait(120);
                if (p === 40 && params.get("updatefail") === "install") throw "Соединение оборвалось во время загрузки.";
            }
        },
        restart_app: (a) => wait(800).then(() => `${state.apps.find((x) => x.id === a.id)?.name} перезапущен.`),
        launch_app: (a) => wait(800).then(() => {
            running.add(a.id);
            next({ apps: state.apps.map((x) => ({ ...x, running: running.has(x.id) })) });
            send();
            return `${state.apps.find((x) => x.id === a.id)?.name} запущен.`;
        }),
        export_settings: () => "Настройки сохранены",
        import_settings: () => result({}, ["Настройки загружены"]),
        reset_stats: () => {},
    };

    mockWindows(location.hash === "#mini" ? "mini" : "main");
    // остальное (окно, диалоги, журнал ошибок) молча ничего не делает
    mockIPC((cmd, args) => commands[cmd]?.(args), { shouldMockEvents: true });

    if (params.has("update")) wait(300).then(() => emit("update", { version: params.get("update"), notes: NOTES }));
    if (params.has("live")) {
        setInterval(() => {
            const [ts, ms] = latency(Date.now()).slice(-1)[0];
            const p = state.link.phase;
            if (p !== "off") emit("latency", [ts, p === "reconnecting" || p === "offline" ? null : ms]);
        }, 5000);
        setInterval(() => emit("stats", stats(Date.now())), 2000);
    }
    // чтобы менять состояние на ходу из консоли или снимающего скрипта
    Object.assign(window, {
        __demo: {
            get state() { return state; },
            phase,
            power: () => power(!state.on),
            patch: (patch: Partial<State>) => { next(patch); send(); },
            emit,
            apps: APP_IDS,
        },
    });
}

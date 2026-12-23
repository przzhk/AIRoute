import { invoke } from "@tauri-apps/api/core";
import type { CheckItem, LatencyPoint, LinkEvent, Options, Result, Route, State, Stats, ToolId, UpdateCheck } from "./types";

export const api = {
    state: () => invoke<State>("get_state"),
    parse: (raw: string) => invoke<{ display: string; scheme: string }>("parse_proxy_cmd", { raw }),
    addProxy: (raw: string, name: string) => invoke<Result>("add_proxy", { raw, name }),
    updateProxy: (id: string, raw: string, name: string) => invoke<Result>("update_proxy", { id, raw, name }),
    removeProxy: (id: string) => invoke<Result>("remove_proxy", { id }),
    setActive: (id: string) => invoke<Result>("set_active", { id }),
    moveProxy: (id: string, up: boolean) => invoke<Result>("move_proxy", { id, up }),
    ping: (id: string) => invoke<number>("ping_proxy", { id }),
    set: <N extends keyof Options>(name: N, value: Options[N]) => invoke<Result>("set_option", { name, value }),
    setExtra: (text: string) => invoke<Result>("set_extra_domains", { text }),
    checks: () => invoke<CheckItem[]>("run_checks"),
    speed: () => invoke<number>("run_speed"),
    stats: () => invoke<Stats>("get_stats"),
    resetStats: () => invoke<void>("reset_stats"),
    latency: () => invoke<LatencyPoint[]>("get_latency"),
    appIcons: (refresh: boolean) => invoke<Record<string, string>>("get_app_icons", { refresh }),
    installedApps: (refresh: boolean) => invoke<Record<string, boolean>>("get_installed_apps", { refresh }),
    restartApp: (id: string) => invoke<string>("restart_app", { id }),
    launchApp: (id: string) => invoke<string>("launch_app", { id }),
    turnOff: () => invoke<Result>("turn_off"),
    /** Закрыть открытые программы перед выключением. Команды в программе пока нет: добавить вместе со слиянием. */
    closeApps: (ids: string[]) => invoke<string>("close_apps", { ids }),
    openLog: () => invoke<void>("open_log"),
    openDir: () => invoke<void>("open_dir"),
    exportSettings: (path: string, withPasswords: boolean) => invoke<string>("export_settings", { path, withPasswords }),
    importSettings: (path: string) => invoke<Result>("import_settings", { path }),
    checkUpdate: () => invoke<UpdateCheck>("check_update"),
    installUpdate: () => invoke<void>("install_update"),
    toggleMini: () => invoke<void>("toggle_mini"),
    showMain: () => invoke<void>("show_main"),
    /** Поставить и подключить инструмент; отклоняется фразой для человека. Ход приходит событием install. */
    installTool: (tool: ToolId) => invoke<void>("install_tool", { tool }),
    cancelInstall: (tool: ToolId) => invoke<void>("cancel_install", { tool }),
    /** Попробовать прокси сейчас, не дожидаясь nextTryAt. */
    retryLink: () => invoke<void>("retry_link"),
    releaseFrozen: () => invoke<Result>("release_frozen"),
    /** Журнал защиты с запуска программы, новые сверху. */
    events: () => invoke<LinkEvent[]>("get_events"),
    routeOf: (address: string) => invoke<Route>("route_of", { address }),
};

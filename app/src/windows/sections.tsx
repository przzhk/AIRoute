import { I } from "../components/Ico";

/** Разделы в порядке меню: этот же порядок у Ctrl+1 … Ctrl+4. */
export const SECTIONS = [
    { id: "home", label: "Главная", icon: I.home },
    { id: "proxies", label: "Прокси", icon: I.servers },
    { id: "apps", label: "Программы", icon: I.apps },
    { id: "settings", label: "Настройки", icon: I.settings },
] as const;

export type Tab = (typeof SECTIONS)[number]["id"];
export const sectionIndex = (tab: Tab) => SECTIONS.findIndex((s) => s.id === tab);

/**
 * Раздел и состояние меню из адреса: только для снимков в браузере (?view=apps&rail=open).
 * В сборке для программы import.meta.env.DEV ложно, и разбор выпадает.
 */
export const demoParam = (name: string) => (import.meta.env.DEV ? new URLSearchParams(location.search).get(name) : null);
/** Раздел из адреса страницы: с ним открывается окно, которое убирали из памяти. */
export const firstTab = (): Tab => SECTIONS.find((s) => s.id === (demoParam("view") ?? location.hash.slice(1)))?.id ?? "home";

import { getCurrentWindow } from "@tauri-apps/api/window";
import { useState, type MouseEvent } from "react";
import logo from "../assets/logo.svg";
import { I, Ico } from "../components/Ico";
import { api } from "../ipc/api";
import { installUpdate } from "../lib/run";

const TABS = [
    ["home", "Главная", I.home],
    ["proxies", "Прокси", I.proxy],
    ["apps", "Программы", I.apps],
    ["sites", "Адреса и трафик", I.traffic],
    ["settings", "Настройки", I.settings],
] as const;
export type Tab = (typeof TABS)[number][0];

type Props = {
    /** Вкладки; null, пока их показывать нечего. */
    nav: { tab: Tab; go: (tab: Tab) => void } | null;
    inSetup: boolean;
    /** Версия новой программы, если она есть. */
    update: string | null;
};

export function Titlebar({ nav, inSetup, update }: Props) {
    const [updating, setUpdating] = useState(false);
    const win = getCurrentWindow();
    const maximize = (e: MouseEvent) => {
        if ((e.target as HTMLElement).dataset.tauriDragRegion !== undefined) win.toggleMaximize();
    };
    const install = () => {
        setUpdating(true);
        installUpdate(() => setUpdating(false));
    };
    return (
        <header className={`titlebar ${update ? "has-upd" : ""}`} data-tauri-drag-region onDoubleClick={maximize}>
            <div className="brand" data-tauri-drag-region><img src={logo} alt="" draggable={false} />AIRoute</div>
            {nav ? (
                <nav className="nav" aria-label="Разделы">
                    {TABS.map(([id, label, icon]) => (
                        <button key={id} aria-current={nav.tab === id ? "page" : undefined} onClick={() => nav.go(id)}><Ico d={icon} />{label}</button>
                    ))}
                </nav>
            ) : <span data-tauri-drag-region />}
            <div className="winbtns">
                {update && !inSetup && (
                    <button className="updpill" disabled={updating} title={`Скачать и установить AIRoute ${update}`} onClick={install}>{updating ? "Обновляю…" : "Обновить"}</button>
                )}
                {!inSetup && (
                    <button title="Мини-окно" aria-label="Мини-окно" onClick={() => api.toggleMini()}>
                        <svg viewBox="0 0 16 16"><rect x="2" y="3" width="12" height="10" rx="2" /><rect x="8" y="8" width="4.5" height="3.5" rx=".8" fill="currentColor" stroke="none" /></svg>
                    </button>
                )}
                <button title="Свернуть" aria-label="Свернуть" onClick={() => win.minimize()}>
                    <svg viewBox="0 0 16 16"><path d="M3.5 8h9" /></svg>
                </button>
                {/* закрытие перехватывает программа и прячет окно в трей: так она знает, что окна не видно */}
                <button className="x" title="Скрыть в трей" aria-label="Скрыть в трей" onClick={() => win.close()}>
                    <svg viewBox="0 0 16 16"><path d="m4 4 8 8M12 4l-8 8" /></svg>
                </button>
            </div>
        </header>
    );
}

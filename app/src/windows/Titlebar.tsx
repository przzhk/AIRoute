import { getCurrentWindow } from "@tauri-apps/api/window";
import type { MouseEvent } from "react";
import { Mark } from "../components/Mark";
import { Tooltip } from "../components/Tooltip";
import { api } from "../ipc/api";

/** Полоса сверху: за неё окно перетаскивают, справа кнопки окна. */
export function Titlebar({ inSetup }: { inSetup: boolean }) {
    const win = getCurrentWindow();
    const maximize = (e: MouseEvent) => {
        if ((e.target as HTMLElement).dataset.tauriDragRegion !== undefined) win.toggleMaximize();
    };
    return (
        <header className="strip" data-tauri-drag-region onDoubleClick={maximize}>
            {/* в мастере первой настройки меню нет: имя программы стоит здесь */}
            {inSetup && <div className="brand" data-tauri-drag-region><Mark />AIRoute</div>}
            <div className="winbtns">
                {!inSetup && (
                    <Tooltip label="Мини-окно" side="bottom">
                        <button type="button" className="mini-btn" aria-label="Мини-окно" onClick={() => api.toggleMini()}>
                            <svg viewBox="0 0 16 16"><rect x="2" y="3" width="12" height="10" rx="2" /><rect x="8" y="8" width="4.5" height="3.5" rx=".8" fill="currentColor" stroke="none" /></svg>
                        </button>
                    </Tooltip>
                )}
                <button type="button" title="Свернуть" aria-label="Свернуть" onClick={() => win.minimize()}>
                    <svg viewBox="0 0 12 12"><path d="M1 6h10" /></svg>
                </button>
                <button type="button" title="Развернуть" aria-label="Развернуть" onClick={() => win.toggleMaximize()}>
                    <svg viewBox="0 0 12 12"><rect x="1.5" y="1.5" width="9" height="9" rx="1.5" /></svg>
                </button>
                {/* закрытие перехватывает программа и прячет окно в трей: так она знает, что окна не видно */}
                <button type="button" className="x" title="Скрыть в трей" aria-label="Скрыть в трей" onClick={() => win.close()}>
                    <svg viewBox="0 0 12 12"><path d="m1.5 1.5 9 9M10.5 1.5l-9 9" /></svg>
                </button>
            </div>
        </header>
    );
}

import { BUNDLED, SHAPE } from "./appLogos";
import { I, Ico } from "./Ico";

/** Значок программы: настоящий из её exe, а если программы на компьютере нет, то встроенный логотип. */
export function AppIcon({ id, icon, size = 40 }: { id: string; icon?: string; size?: number }) {
    // У ChatGPT значок в exe прозрачный: тёмный узел пропадает на тёмном фоне. Берём встроенную плитку.
    const own = id === "chatgpt" ? undefined : icon;
    const src = own ?? BUNDLED[id];
    const shape = own ? "" : (SHAPE[id] ?? (src ? "plate" : "none"));
    return (
        <span className={shape ? `app-ico ${shape}` : "app-ico"} style={{ width: size, height: size }}>
            {src ? <img src={src} alt="" draggable={false} /> : <Ico d={I.apps} />}
        </span>
    );
}

import { BUNDLED } from "./appLogos";
import { I, Ico } from "./Ico";

/** Значок программы: настоящий из её exe, а если программы на компьютере нет, то встроенный логотип. */
export function AppIcon({ id, icon, size = 40 }: { id: string; icon?: string; size?: number }) {
    const src = icon ?? BUNDLED[id];
    return (
        <span className={`app-ico ${icon ? "" : src ? "plate" : "none"}`} style={{ width: size, height: size }}>
            {src ? <img src={src} alt="" draggable={false} /> : <Ico d={I.apps} />}
        </span>
    );
}

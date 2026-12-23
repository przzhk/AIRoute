import { formatUptime } from "../lib/format";
import { useClock } from "../store/clock";

/** Тикает сама: раз в секунду перерисовывается только эта строка. */
export function Uptime({ since }: { since: number }) {
    const text = useClock(() => formatUptime(Math.max(0, Math.floor((Date.now() - since) / 1000))));
    return <span className="uptime">Работает {text}</span>;
}

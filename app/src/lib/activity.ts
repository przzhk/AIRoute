// Кто из станций передал данные между двумя отсчётами трафика. Счётчики в stats накопительные.
import type { HostStat } from "../ipc/types";

export const matches = (host: string, domain: string) => host === domain || host.endsWith(`.${domain}`);

/**
 * Номера станций, через которые прошли байты. Первый отсчёт (prev === null) ничего не даёт: неизвестно,
 * когда они прошли. Уменьшившийся счётчик значит сброс, а не трафик.
 */
export function active(prev: HostStat[] | null, next: HostStat[], stations: { domains: string[] }[]): number[] {
    if (!prev) return [];
    const before = new Map(prev.map((h) => [h.host, h.up + h.down]));
    const moved = next.filter((h) => h.up + h.down > (before.get(h.host) ?? 0)).map((h) => h.host);
    return stations.flatMap((s, i) => (moved.some((host) => s.domains.some((d) => matches(host, d))) ? [i] : []));
}

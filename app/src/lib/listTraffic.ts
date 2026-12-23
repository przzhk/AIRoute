// Чей это сайт и сколько через него прошло. Без DOM: проверяется тестами.
import type { HostStat } from "../ipc/types";

export type AddressList = { key: string; domains: string[] };

/** Адрес из списка покрывает себя и все поддомены. */
export const covers = (domain: string, host: string) => host === domain || host.endsWith(`.${domain}`);

/** Свой список адресов, как он сохранён в программе: через пробелы, запятые или по строкам. */
export const splitAddresses = (text: string) => text.split(/[\s,;]+/).filter(Boolean);

/** Список, к которому относится сайт: побеждает самый точный (длинный) адрес, при равенстве — тот, что раньше. */
export function ownerOf(host: string, lists: AddressList[]): string | null {
    const name = host.toLowerCase().replace(/\.$/, "");
    let best: string | null = null;
    let length = 0;
    for (const list of lists) {
        for (const domain of list.domains) {
            if (domain.length > length && covers(domain, name)) {
                best = list.key;
                length = domain.length;
            }
        }
    }
    return best;
}

export type Traffic = { bytes: number; hosts: HostStat[] };

/** Раскладывает сайты по спискам. rest — то, что не попало ни в один (например, через переменные окружения). */
export function splitTraffic(hosts: HostStat[], lists: AddressList[]) {
    const by = new Map<string, Traffic>();
    const rest: Traffic = { bytes: 0, hosts: [] };
    for (const host of hosts) {
        const key = ownerOf(host.host, lists);
        let into = key === null ? rest : by.get(key);
        if (!into) {
            into = { bytes: 0, hosts: [] };
            by.set(key!, into);
        }
        into.bytes += host.up + host.down;
        into.hosts.push(host);
    }
    return { by, rest };
}

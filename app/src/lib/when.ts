// Когда что-то случилось, словами. Часы передаются снаружи.
const time = new Intl.DateTimeFormat("ru-RU", { hour: "2-digit", minute: "2-digit" });
const day = new Intl.DateTimeFormat("ru-RU", { day: "numeric", month: "long" });

export function fmtWhen(ts: number, now: number): string {
    const start = new Date(now).setHours(0, 0, 0, 0);
    const at = time.format(ts);
    if (ts >= start) return `сегодня в ${at}`;
    if (ts >= new Date(start - 1).setHours(0, 0, 0, 0)) return `вчера в ${at}`;
    return `${day.format(ts)} в ${at}`;
}

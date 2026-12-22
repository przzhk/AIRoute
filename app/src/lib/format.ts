// Форматтеры Intl создаются один раз: каждый новый заметно дороже самого форматирования.
const oneDecimal = new Intl.NumberFormat("ru-RU", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const regions = new Intl.DisplayNames(["ru"], { type: "region" });
const conjunction = new Intl.ListFormat("ru", { type: "conjunction" });

export const errText = (e: unknown) => (typeof e === "string" ? e : (e as Error)?.message ?? String(e));

export const capitalize = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

export const fmtSpeed = (mbit: number) => oneDecimal.format(mbit);

export const fmtBytes = (n: number) => {
    if (n < 1024) return `${n} Б`;
    const u = ["КБ", "МБ", "ГБ", "ТБ"];
    let i = -1;
    do { n /= 1024; i++; } while (n >= 1024 && i < u.length - 1);
    return `${n.toFixed(n < 10 ? 1 : 0)} ${u[i]}`;
};

/** Название страны по коду; незнакомый код остаётся как есть. */
export const countryName = (code: string) => {
    if (!code) return "";
    try { return regions.of(code.toUpperCase()) ?? code; } catch { return code; }
};

export const listText = (items: string[]) => conjunction.format(items);

export const formatUptime = (seconds: number) => {
    const p = (n: number) => String(n).padStart(2, "0");
    return `${p(Math.floor(seconds / 3600))}:${p(Math.floor((seconds / 60) % 60))}:${p(seconds % 60)}`;
};

/** Оценка задержки: класс цвета и слово. undefined — замеров ещё не было, null — связи нет. */
export const quality = (ms: number | null | undefined): [string, string] =>
    ms === undefined ? ["st-idle", "измеряю"]
    : ms === null ? ["st-fail", "нет связи"]
    : ms < 250 ? ["st-on", "отлично"]
    : ms < 600 ? ["st-idle", "нормально"]
    : ["st-direct", "медленно"];

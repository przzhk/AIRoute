// Что написано на поле в каждой фазе. Без времени: обратный отсчёт передаётся готовым числом.
import type { LinkPhase } from "../../ipc/types.ts";
import { countryName, listText } from "../../lib/format.ts";

// первые части, которые в названии не склоняются: «Коста-Рику», «Сьерра-Леоне»
const FIXED = ["Папуа", "Коста", "Сьерра", "Буркина"];

/** «через Нидерланды», «через Германию», «через Южную Корею»: название страны в винительном падеже. */
export function accusative(name: string) {
    return name.split(" ").map((word) => word.split("-").map((part) => {
        if (FIXED.includes(part) || /уа$/.test(part) || part === part.toUpperCase()) return part;
        return part.replace(/ая$/, "ую").replace(/ия$/, "ию").replace(/а$/, "у").replace(/я$/, "ю");
    }).join("-")).join(" ");
}

// страны, где сервисы ИИ закрыты: для них фраза склоняется, остальные называются отдельно
const WHERE: Record<string, string> = {
    RU: "в России", BY: "в Беларуси", CN: "в Китае", IR: "в Иране", KP: "в Северной Корее", CU: "на Кубе",
    SY: "в Сирии", HK: "в Гонконге", MO: "в Макао", VE: "в Венесуэле", AF: "в Афганистане",
};
export const exitedIn = (code: string) => {
    const where = WHERE[code.toUpperCase()];
    if (where) return `Прокси вышел ${where}.`;
    return code ? `Прокси вышел в стране, где сервисы ИИ закрыты: ${countryName(code)}.` : "Прокси вышел в стране, где сервисы ИИ закрыты.";
};

const WORD: Record<LinkPhase, string> = {
    off: "Выключено", starting: "Включаю", online: "Включено", checking: "Проверяю", reconnecting: "Нет связи", offline: "Нет сети", blocked: "Стоп",
};
export const stateWord = (phase: LinkPhase, country: string) => (phase === "blocked" && country ? `Стоп: ${countryName(country)}` : WORD[phase]);

/** Что написано под прокси на линии. */
export function proxyLabel(phase: LinkPhase, country: string) {
    if (phase === "reconnecting") return "Не отвечает";
    if (phase === "offline") return "Нет сети";
    return country || "Прокси";
}

export type Facts = {
    phase: LinkPhase;
    country: string;
    /** Причина от программы, уже фразой. */
    reason: string;
    onBackup: boolean;
    /** Название прокси, которым пользуемся. */
    proxy: string;
    protect: boolean;
    released: boolean;
    frozen: string[];
    /** Секунды до следующей попытки; null, если она не назначена. */
    retryIn: number | null;
};

const frozenText = (names: string[]) => `${listText(names)} ${names.length > 1 ? "заморожены" : "заморожен"}`;

function closed(f: Facts) {
    if (!f.protect) return "Защита от утечки выключена: программы могут выйти в сеть напрямую.";
    if (f.released) return "Программы разморожены, но сервисы ИИ остаются закрытыми.";
    if (f.frozen.length) return `${frozenText(f.frozen)}.`;
    return "Сервисы ИИ закрыты.";
}

/** Причина от программы приходит без точки: дописываем, чтобы фразы не слипались. */
const sentence = (text: string) => (/[.!?…]$/.test(text) ? text : `${text}.`);

/** Фраза под словом состояния. */
export function explain(f: Facts) {
    switch (f.phase) {
        case "off": return "Программы ИИ выходят в сеть напрямую, через ваш обычный адрес.";
        case "starting": return f.reason ? sentence(f.reason) : "Запускаю соединение и узнаю страну выхода. Это несколько секунд.";
        case "checking": return f.reason ? sentence(f.reason) : "Что-то изменилось в сети. Проверяю прокси, прежде чем пускать программы дальше.";
        case "online":
            if (f.onBackup) return `Основной прокси не отвечает, работает запасной «${f.proxy}». Вернусь, когда основной оживёт.`;
            if (f.reason) return sentence(f.reason);
            return f.country ? `Программы ИИ выходят в сеть через ${accusative(countryName(f.country))}.` : "Программы ИИ выходят в сеть через прокси.";
        case "offline": return `Нет подключения к сети. ${closed(f)}`;
        case "blocked": return `${exitedIn(f.country)} ${closed(f)}`;
        case "reconnecting": {
            const next = f.retryIn === null ? "Пробуем снова." : f.retryIn > 0 ? `Пробуем снова через ${f.retryIn} с.` : "Пробуем снова…";
            return `${sentence(f.reason || "Прокси не отвечает")} ${closed(f)} ${next}`;
        }
    }
}

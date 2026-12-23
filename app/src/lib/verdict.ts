// Слова о маршруте: что идёт через прокси, что нет и почему. Без DOM: проверяется тестами.
import type { LinkPhase, Route } from "../ipc/types";

export type Tone = "good" | "warn" | "danger" | "idle" | "frost";
export type Verdict = { tone: Tone; word: string; why?: string };

type Facts = {
    /** Главный переключатель AIRoute. */
    on: boolean;
    /** Переключатель этой программы или набора. */
    chosen: boolean;
    phase: LinkPhase;
    frozen?: boolean;
    /** Защита включена: без связи выход закрыт. Без неё обещать это нельзя. */
    protect?: boolean;
    /** Программа сейчас открыта: тогда «напрямую» заметнее. */
    running?: boolean;
};

/** Куда сейчас идёт программа или набор адресов. */
export function verdict({ on, chosen, phase, frozen, running, protect = true }: Facts): Verdict {
    if (frozen) return { tone: "frost", word: "заморожена", why: "ждёт связь с прокси" };
    if (!chosen) return { tone: on && running ? "warn" : "idle", word: "напрямую", why: "переключатель выключен" };
    if (!on) return { tone: "idle", word: "напрямую", why: "AIRoute выключен" };
    const shut = protect ? "выход закрыт" : "нет связи";
    switch (phase) {
        case "online": return { tone: "good", word: "через прокси" };
        case "off":
        case "starting":
        case "checking": return { tone: "idle", word: "подключается", why: "проверяем прокси" };
        case "reconnecting": return { tone: "warn", word: shut, why: "прокси не отвечает" };
        case "offline": return { tone: "warn", word: shut, why: "нет сети" };
        case "blocked": return { tone: "danger", word: shut, why: "страна прокси не подходит" };
    }
}

export type Answer = { tone: Tone; title: string; text: string; /** Предложить добавить в свои адреса. */ addable: boolean };

type Where = {
    on: boolean;
    phase: LinkPhase;
    /** Название списка, по которому программа решила маршрут; null — это свой адрес или списка нет. */
    list: string | null;
    /** Выключенный список, в котором этот адрес всё же есть. */
    offList: string | null;
};

/** Ответ на «Куда идёт адрес?». Программа отвечает по спискам, а включено ли всё и есть ли связь — добавляем здесь. */
export function routeAnswer(route: Route, { on, phase, list, offList }: Where): Answer {
    const from = list ? `Есть в списке «${list}».` : "Это один из ваших адресов.";
    if (route.route === "blocked") {
        return on
            ? { tone: "danger", title: "Не открывается", text: `Адрес слежки или рекламы из списка «${list ?? "AIRoute"}»: программа его не пропускает.`, addable: false }
            : { tone: "idle", title: "Напрямую", text: "AIRoute выключен. Когда включите, этот адрес слежки или рекламы не будет открываться.", addable: false };
    }
    if (route.route === "direct") {
        return offList
            ? { tone: "idle", title: "Напрямую", text: `Есть в списке «${offList}», но его переключатель выключен.`, addable: false }
            : { tone: "idle", title: "Напрямую", text: "Этого адреса нет в списках.", addable: true };
    }
    if (!on) return { tone: "idle", title: "Напрямую", text: `${from} AIRoute выключен, после включения пойдёт через прокси.`, addable: false };
    if (phase === "online") return { tone: "good", title: "Через прокси", text: from, addable: false };
    if (phase === "starting" || phase === "checking" || phase === "off") {
        return { tone: "idle", title: "Подключаемся", text: `${from} Пойдёт через прокси, как только связь будет проверена.`, addable: false };
    }
    return { tone: "danger", title: "Сейчас закрыт", text: `${from} Связи с прокси нет, а напрямую он не выпускается.`, addable: false };
}

/** «Claude, ChatGPT и ещё 3»: больше трёх названий в одной строке не читаются. */
export function shortList(names: string[], limit = 3): string {
    if (names.length <= 1) return names[0] ?? "";
    if (names.length <= limit) return `${names.slice(0, -1).join(", ")} и ${names[names.length - 1]}`;
    return `${names.slice(0, limit - 1).join(", ")} и ещё ${names.length - limit + 1}`;
}

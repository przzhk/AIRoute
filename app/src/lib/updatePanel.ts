// Что показывает панель обновлений. Без React, чтобы проверяться отдельно.

export type UpdateStep = "never" | "latest" | "checking" | "uncheckable" | "available" | "downloading" | "installing" | "failed";

export type UpdateFacts = {
    /** Есть ли новая версия. */
    found: boolean;
    /** Нажали «Обновить», и программа ещё не ответила. */
    installing: boolean;
    /** Сколько скачано; null, если хода ещё нет или сервер не назвал размер. */
    percent: number | null;
    /** Почему не установилось. */
    error: string | null;
    checking: boolean;
    checkError: string | null;
    offline: boolean;
    /** Проверка хоть раз удавалась. */
    checked: boolean;
};

export function updateStep(f: UpdateFacts): UpdateStep {
    if (f.found) {
        if (f.installing || f.percent !== null) return f.percent !== null && f.percent >= 100 ? "installing" : "downloading";
        return f.error ? "failed" : "available";
    }
    if (f.checking) return "checking";
    if (f.checkError || f.offline) return "uncheckable";
    return f.checked ? "latest" : "never";
}

/** «Что нового» построчно: без заголовков, значков списка и ссылки на все изменения. */
export function noteLines(notes: string | null | undefined) {
    return (notes ?? "").split("\n")
        .map((line) => line.trim())
        .filter((line) => line && !line.startsWith("#") && !/full changelog/i.test(line))
        .map((line) => line.replace(/^[-*•]\s+/, "").replace(/\*\*|`/g, ""));
}

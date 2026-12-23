/**
 * Подсказки «прогреваются»: первая ждёт, чтобы не выскакивать от случайного пролёта мыши,
 * а соседние, пока человек их читает, открываются сразу. Часы передаются снаружи ради тестов.
 */
export function warmup(now: () => number, wait = 400, cool = 300) {
    let open = 0;
    let closedAt = -Infinity;
    return {
        /** Сколько ждать перед показом; 0 значит «сразу и без движения». */
        delay: () => (open > 0 || now() - closedAt < cool ? 0 : wait),
        shown: () => { open++; },
        hidden: () => {
            open = Math.max(0, open - 1);
            closedAt = now();
        },
    };
}

// Чистая логика интерфейса: без DOM и без ожиданий. Запуск: npm test (Node сам убирает типы).
import assert from "node:assert/strict";
import { test } from "node:test";
import { revealed } from "../src/lib/motion.ts";
import { parseBounded } from "../src/lib/number.ts";
import { railStep, sectionShortcut } from "../src/lib/railKeys.ts";
import { warmup } from "../src/lib/warmup.ts";

test("число из поля подгоняется к границам и говорит об этом", () => {
    assert.deepEqual(parseBounded(" 15 ", 1, 1440), { value: 15, inRange: true });
    assert.deepEqual(parseBounded("0", 1, 1440), { value: 1, inRange: false });
    assert.deepEqual(parseBounded("9000", 1, 1440), { value: 1440, inRange: false });
    for (const bad of ["", "abc", "1.5", "-3", "1e3"]) assert.equal(parseBounded(bad, 1, 1440), null, bad);
});

test("первая подсказка ждёт, соседняя открывается сразу, после паузы снова ждёт", () => {
    let now = 1000;
    const warm = warmup(() => now, 400, 300);
    assert.equal(warm.delay(), 400);
    warm.shown();
    assert.equal(warm.delay(), 0);
    warm.hidden();
    now += 200;
    assert.equal(warm.delay(), 0);
    now += 200;
    assert.equal(warm.delay(), 400);
});

test("стрелки ходят по меню по кругу", () => {
    assert.equal(railStep("ArrowDown", 4, 5), 0);
    assert.equal(railStep("ArrowUp", 0, 5), 4);
    assert.equal(railStep("End", 1, 5), 4);
    assert.equal(railStep("Home", 3, 5), 0);
    assert.equal(railStep("Enter", 3, 5), null);
});

test("разделы открываются только по Ctrl+цифра", () => {
    const press = (code: string, more: object = {}) => ({ code, ctrlKey: true, altKey: false, shiftKey: false, metaKey: false, ...more });
    assert.equal(sectionShortcut(press("Digit1"), 4), 0);
    assert.equal(sectionShortcut(press("Numpad4"), 4), 3);
    assert.equal(sectionShortcut(press("Digit5"), 4), null);
    assert.equal(sectionShortcut(press("Digit1", { ctrlKey: false }), 4), null);
    assert.equal(sectionShortcut(press("Digit1", { altKey: true }), 4), null);
});

test("раскрытие разворачивается с того места, где его застали", () => {
    assert.equal(revealed(true, 0, 0.5), 0.5);
    // открывали, развернули на половине, закрывают: с половины до нуля
    assert.equal(revealed(false, 0.5, 0.5), 0.25);
    assert.equal(revealed(false, 1, 1), 0);
});

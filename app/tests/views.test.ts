// Логика страниц «Программы», «Настройки» и мастера: без DOM и без ожиданий.
import assert from "node:assert/strict";
import { noteLines, updateStep } from "../src/lib/updatePanel.ts";
import { test } from "node:test";
import { installBlock, toolVerdict } from "../src/lib/tools.ts";
import { ownerOf, splitAddresses, splitTraffic } from "../src/lib/listTraffic.ts";
import { routeAnswer, shortList, verdict } from "../src/lib/verdict.ts";
import { fmtWhen } from "../src/lib/when.ts";

const lists = [
    { key: "claude", domains: ["claude.ai", "anthropic.com"] },
    { key: "google", domains: ["google.com"] },
    { key: "gemini", domains: ["gemini.google.com"] },
    { key: "own", domains: ["example.org"] },
];
const host = (name: string, down: number) => ({ host: name, up: 0, down, conns: 1, errors: 0 });

test("сайт принадлежит самому точному адресу вместе с поддоменами", () => {
    assert.equal(ownerOf("claude.ai", lists), "claude");
    assert.equal(ownerOf("API.anthropic.com.", lists), "claude");
    assert.equal(ownerOf("x.gemini.google.com", lists), "gemini");
    assert.equal(ownerOf("mail.google.com", lists), "google");
    assert.equal(ownerOf("notclaude.ai", lists), null);
});

test("трафик раскладывается по спискам, остальное не теряется", () => {
    const { by, rest } = splitTraffic([host("claude.ai", 5), host("api.anthropic.com", 7), host("ollama.com", 3)], lists);
    assert.equal(by.get("claude")!.bytes, 12);
    assert.equal(by.get("claude")!.hosts.length, 2);
    assert.equal(rest.bytes, 3);
    assert.equal(by.get("google"), undefined);
});

test("свои адреса читаются из сохранённого списка", () => {
    assert.deepEqual(splitAddresses("a.com\nb.org, c.net;d.io  "), ["a.com", "b.org", "c.net", "d.io"]);
    assert.deepEqual(splitAddresses(""), []);
});

test("строка программы говорит, куда она идёт и почему", () => {
    const base = { on: true, chosen: true, phase: "online" as const };
    assert.deepEqual(verdict(base), { tone: "good", word: "через прокси" });
    assert.equal(verdict({ ...base, chosen: false }).why, "переключатель выключен");
    assert.equal(verdict({ ...base, chosen: false, running: true }).tone, "warn");
    assert.equal(verdict({ ...base, on: false, phase: "off" }).why, "AIRoute выключен");
    assert.equal(verdict({ ...base, phase: "reconnecting" }).word, "выход закрыт");
    assert.equal(verdict({ ...base, phase: "reconnecting", protect: false }).word, "нет связи");
    assert.equal(verdict({ ...base, phase: "blocked" }).tone, "danger");
    assert.equal(verdict({ ...base, phase: "blocked", frozen: true }).word, "заморожен");
});

test("ответ на «Куда идёт адрес?» учитывает выключатель и связь, а не только списки", () => {
    const claude = { host: "claude.ai", route: "proxy" as const, group: "claude" };
    const at = { on: true, phase: "online" as const, list: "Claude", offList: null };
    assert.equal(routeAnswer(claude, at).title, "Через прокси");
    assert.equal(routeAnswer(claude, { ...at, on: false, phase: "off" }).title, "Напрямую");
    assert.equal(routeAnswer(claude, { ...at, phase: "reconnecting" }).title, "Сейчас закрыт");
    assert.match(routeAnswer({ host: "x.ru", route: "direct", group: null }, { ...at, list: null }).text, /нет в списках/);
    assert.equal(routeAnswer({ host: "x.ru", route: "direct", group: null }, { ...at, list: null }).addable, true);
    const off = routeAnswer({ host: "perplexity.ai", route: "direct", group: null }, { ...at, list: null, offList: "Perplexity" });
    assert.equal(off.addable, false);
    assert.match(off.text, /Perplexity/);
    assert.equal(routeAnswer({ host: "a.claude.ai", route: "blocked", group: "claude" }, at).title, "Не открывается");
});

test("длинный список названий обрезается словами", () => {
    assert.equal(shortList([]), "");
    assert.equal(shortList(["Claude", "ChatGPT"]), "Claude и ChatGPT");
    assert.equal(shortList(["Claude", "ChatGPT", "Grok"]), "Claude, ChatGPT и Grok");
    assert.equal(shortList(["a", "b", "c", "d", "e"]), "a, b и ещё 3");
});

test("ставить инструмент можно только при проверенной связи", () => {
    assert.equal(installBlock(true, "online"), null);
    for (const phase of ["starting", "checking", "reconnecting", "offline", "blocked"] as const) assert.ok(installBlock(true, phase), phase);
    assert.match(installBlock(false, "off")!, /включите AIRoute/);
});

test("установленный инструмент: открытый просит перезапуск, неподключённый объясняет почему", () => {
    const tool = { installed: true, connected: true, running: false };
    assert.equal(toolVerdict(tool, true, true, "Claude").word, "Подключён");
    assert.match(toolVerdict({ ...tool, running: true }, true, true, "Claude").why!, /откройте заново/);
    assert.match(toolVerdict({ ...tool, connected: false }, false, true, "Claude").why!, /включите AIRoute/);
    assert.match(toolVerdict({ ...tool, connected: false }, true, false, "Claude").why!, /«Claude»/);
});

test("время проверки: сегодня, вчера, дата", () => {
    const now = new Date(2026, 11, 23, 15, 0).getTime();
    assert.equal(fmtWhen(new Date(2026, 11, 23, 0, 5).getTime(), now), "сегодня в 00:05");
    assert.equal(fmtWhen(new Date(2026, 11, 22, 23, 59).getTime(), now), "вчера в 23:59");
    assert.equal(fmtWhen(new Date(2026, 11, 12, 18, 0).getTime(), now), "12 декабря в 18:00");
});

test("панель обновлений: что показывать", () => {
    const base = { found: false, installing: false, percent: null, error: null, checking: false, checkError: null, offline: false, checked: true };
    assert.equal(updateStep(base), "latest");
    assert.equal(updateStep({ ...base, checked: false }), "never");
    assert.equal(updateStep({ ...base, checking: true }), "checking");
    assert.equal(updateStep({ ...base, offline: true }), "uncheckable");
    assert.equal(updateStep({ ...base, checkError: "нет ответа" }), "uncheckable");
    const found = { ...base, found: true };
    assert.equal(updateStep(found), "available");
    assert.equal(updateStep({ ...found, installing: true }), "downloading");
    assert.equal(updateStep({ ...found, installing: true, percent: 40 }), "downloading");
    assert.equal(updateStep({ ...found, installing: true, percent: 100 }), "installing");
    assert.equal(updateStep({ ...found, error: "оборвалось" }), "failed");
});

test("что нового построчно", () => {
    assert.deepEqual(noteLines("## Что нового\r\n\r\n- **Первое**\n* второе\nтретье\n**Full Changelog**: https://example.com"), ["Первое", "второе", "третье"]);
    assert.deepEqual(noteLines(null), []);
});

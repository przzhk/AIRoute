// Схема линий: где что стоит, как идёт одно общее время и что написано в каждой фазе.
import assert from "node:assert/strict";
import { test } from "node:test";
import { layout, length, rounded } from "../src/components/scheme/geometry.ts";
import { arrived, at, fraction, plan, samples } from "../src/components/scheme/scene.ts";
import { exposed, stations } from "../src/components/scheme/stations.ts";
import { accusative, explain, type Facts, stateWord } from "../src/components/scheme/words.ts";
import { chartGeometry } from "../src/components/chartGeometry.ts";
import { active } from "../src/lib/activity.ts";
import { visibleLatency } from "../src/lib/latency.ts";
import type { State } from "../src/ipc/types.ts";

test("станции не наезжают друг на друга и на края при любом числе и размере", () => {
    for (const w of [570, 580, 700, 760, 884]) for (const h of [272, 320, 372]) for (let n = 1; n <= 6; n++) {
        const l = layout(w, h, n);
        assert.equal(l.branches.length, n);
        assert.ok(l.tileX + l.tile + 14 + l.labelW <= w, "подпись помещается по ширине");
        l.branches.forEach((b, i) => {
            assert.ok(b.y - l.tile / 2 >= 12 && b.y + l.tile / 2 <= h - 12, `станция ${i} из ${n} внутри поля ${w}x${h}`);
            if (i) assert.ok(b.y - l.branches[i - 1].y >= l.tile + 2 * l.ring + 2, `между станциями есть зазор ${w}x${h} n=${n}`);
            assert.deepEqual(b.points[0], [l.forkX, l.base]);
            assert.deepEqual(b.points.at(-1), [l.tileX - 2, b.y]);
            assert.equal(b.len, length(b.points));
        });
        // по порядку слева направо: компьютер, выключатель, преграда, прокси, развилка, станции
        assert.ok(l.pcX + l.pcSize / 2 < l.swX - 46);
        assert.ok(l.swX - l.pcX >= 100 && l.proxyX - l.swX >= 90, `подписи под узлами не слипаются ${w}`);
        assert.ok(l.swX + 46 < l.barX, `выключатель не под преградой ${w}`);
        assert.ok(l.proxyX + l.proxyR < l.forkX);
        assert.ok(l.forkX < l.trunkX && l.trunkX < l.tileX);
    }
});

test("повороты линии скругляются, концы остаются на месте", () => {
    const d = rounded([[0, 0], [100, 0], [100, 100]]);
    assert.equal(d, "M0 0L89 0Q100 0 100 11L100 100");
    assert.equal(rounded([[0, 0], [50, 0]]), "M0 0L50 0");
});

const off = { flood: 0, reach: 0 };
const on = { flood: 1, reach: 900 };

test("включение: заливка от выключателя, линия следом, всё меньше 900 мс", () => {
    const move = plan(off, on);
    assert.equal(move.kind, "flood");
    assert.ok(move.duration < 900);
    assert.deepEqual(at(move, 0), off);
    assert.deepEqual(at(move, move.duration), on);
    const early = at(move, 80);
    assert.ok(early.flood > 0 && early.reach === 0, "сначала цвет, потом линия");
    const times = samples(move);
    assert.equal(times[0], 0);
    assert.equal(times.at(-1), move.duration);
    times.slice(1).forEach((t, i) => assert.ok(at(move, t).reach >= at(move, times[i]).reach));
});

test("разворот с любого момента начинается ровно с того, что на экране", () => {
    const up = plan(off, on);
    const caught = at(up, 300);
    const back = plan(caught, off);
    assert.equal(back.kind, "drain");
    assert.deepEqual(at(back, 0), caught);
    assert.deepEqual(at(back, back.duration), off);
    const again = plan(at(back, 100), on);
    assert.deepEqual(at(again, 0), at(back, 100));
});

test("опасность быстрая, восстановление мягче, покой не движется", () => {
    const cut = { flood: 1, reach: 400 };
    assert.equal(plan(on, cut).kind, "snap");
    assert.equal(plan(on, cut).duration, 200);
    assert.equal(plan(cut, on).kind, "recover");
    assert.ok(plan(cut, on).duration > 200);
    assert.equal(plan(on, on).duration, 0);
    assert.equal(fraction(450, 400, 100), 0.5);
    assert.equal(fraction(0, 400, 100), 0);
    assert.equal(arrived(1000, 500), 1);
    assert.equal(arrived(464, 500), 0);
});

const group = (id: string, ...domains: string[]) => ({ id, name: id, hint: "", domains });
const app = (id: "claude" | "chatgpt" | "antigravity" | "cursor", name: string, running: boolean) => ({ id, name, running, routed: true });
const state = (patch: Partial<State> = {}) => ({
    on: true,
    link: { phase: "online", since: 0, reason: "", attempt: 0, nextTryAt: null, onBackup: false },
    guard: { protect: true, freeze: true, released: false, frozen: [] },
    groups: [group("claude", "claude.ai"), group("openai", "chatgpt.com"), group("antigravity", "antigravity.google"), group("other", "perplexity.ai")],
    groupsOn: { claude: true, openai: true, antigravity: false },
    presets: [group("cursor", "cursor.sh"), group("github", "github.com")],
    presetsOn: {},
    extraDomains: "",
    apps: [app("claude", "Claude", true), app("chatgpt", "ChatGPT", false), app("antigravity", "Antigravity", false), app("cursor", "Grok Build", false)],
    ...patch,
}) as State;

test("на схеме только установленные или включённые программы, остальные адреса одной станцией", () => {
    const list = stations(state(), { antigravity: false, cursor: false });
    assert.deepEqual(list.map((s) => [s.id, s.status]), [["claude", "Работает"], ["chatgpt", "Не запущен"]]);

    const installed = stations(state(), {});
    assert.deepEqual(installed.map((s) => [s.id, s.on, s.status]).slice(2), [["antigravity", false, "Напрямую"], ["cursor", false, "Напрямую"]]);

    const web = stations(state({ groupsOn: { claude: true, openai: true, other: true }, presetsOn: { github: true } }), { antigravity: false, cursor: false });
    const rest = web.at(-1)!;
    assert.equal(rest.name, "Другие адреса");
    assert.deepEqual(rest.domains, ["github.com", "perplexity.ai"]);
    const one = stations(state({ presetsOn: { github: true } }), {}).at(-1)!;
    assert.deepEqual([one.name, one.logo, one.status], ["github", "github", "Через прокси"]);
    const broken = { ...state().link, phase: "blocked" as const };
    assert.equal(stations(state({ presetsOn: { github: true }, link: broken }), {}).at(-1)!.status, "Закрыт");
    assert.deepEqual([rest.logo, stations(state({ presetsOn: { github: true }, extraDomains: "a.example", link: broken }), {}).at(-1)!.status], [undefined, "Закрыты"]);
    assert.equal(stations(state({ extraDomains: "a.example\n\n b.example " }), {}).at(-1)!.domains.join(), "a.example,b.example");
});

test("замороженная программа и предупреждение перед выключением", () => {
    const st = state({ guard: { protect: true, freeze: true, released: false, frozen: [{ id: "claude", name: "Claude", processes: 3, since: 0 }] } });
    assert.deepEqual([stations(st, {})[0].frozen, stations(st, {})[0].status], [true, "Заморожен"]);
    assert.deepEqual(exposed(st), ["Claude"]);
    assert.deepEqual(exposed(state({ on: false })), []);
});

const facts = (patch: Partial<Facts>): Facts => ({
    phase: "online", country: "NL", reason: "", onBackup: false, proxy: "Мой", protect: true, released: false, frozen: [], retryIn: null, ...patch,
});

test("слова фазы: страна в нужном падеже, кто заморожен и когда следующая попытка", () => {
    assert.equal(explain(facts({})), "Программы ИИ выходят в сеть через Нидерланды.");
    assert.deepEqual(["Германия", "Южная Корея", "Гвинея-Бисау", "США", "Коста-Рика", "Папуа — Новая Гвинея"].map(accusative),
        ["Германию", "Южную Корею", "Гвинею-Бисау", "США", "Коста-Рику", "Папуа — Новую Гвинею"]);
    assert.equal(stateWord("blocked", "RU"), "Стоп: Россия");
    assert.equal(stateWord("blocked", ""), "Стоп");
    assert.equal(explain(facts({ phase: "blocked", country: "RU", frozen: ["Claude"] })), "Прокси вышел в России. Claude заморожен.");
    assert.equal(explain(facts({ phase: "reconnecting", reason: "Прокси не отвечает: тайм-аут", frozen: ["Claude", "ChatGPT"], retryIn: 8 })),
        "Прокси не отвечает: тайм-аут. Claude и ChatGPT заморожены. Пробуем снова через 8 с.");
    assert.match(explain(facts({ phase: "reconnecting", protect: false, retryIn: 0 })), /Защита от утечки выключена.*Пробуем снова…$/);
    assert.match(explain(facts({ phase: "offline", released: true })), /разморожены.*закрытыми/);
    assert.match(explain(facts({ onBackup: true })), /запасной «Мой»/);
});

test("капсулы только там, где счётчики выросли", () => {
    const host = (name: string, up: number) => ({ host: name, up, down: 0, conns: 1, errors: 0 });
    const list = [{ domains: ["claude.ai"] }, { domains: ["chatgpt.com"] }];
    assert.deepEqual(active(null, [host("claude.ai", 5)], list), []);
    assert.deepEqual(active([host("claude.ai", 5), host("chatgpt.com", 5)], [host("claude.ai", 9), host("chatgpt.com", 5)], list), [0]);
    assert.deepEqual(active([], [host("api.chatgpt.com", 1), host("notchatgpt.com", 1)], list), [1]);
    assert.deepEqual(active([host("claude.ai", 50)], [host("claude.ai", 0)], list), []);
});

test("без связи нет свежих замеров, а график кончается там, где они кончились", () => {
    const points: [number, number | null][] = [[0, 80], [5000, 90], [10000, 85], [15000, null], [20000, 70]];
    assert.deepEqual(visibleLatency(points, "online", 0), points);
    assert.deepEqual(visibleLatency(points, "off", 10000).map((p) => p[0]), [0, 5000]);
    assert.deepEqual(visibleLatency(points, "reconnecting", 10000).map((p) => p[1]), [80, 90, null]);

    const live = chartGeometry(points.slice(0, 3), 400, 100, 12000);
    const ended = chartGeometry(points.slice(0, 3), 400, 100, 212000);
    assert.ok(live.head && !ended.head);
    assert.ok(ended.lines[0].at(-1)![0] < live.lines[0].at(-1)![0] - 100);
});

test("место точки на графике — её время, а не номер", () => {
    // середина графика — пять минут назад, сколько бы замеров ни было после
    const { lines, gaps } = chartGeometry([[300000, 80], [330000, 90], [345000, null], [360000, 85], [500000, 70], [600000, null]], 436, 100, 600000);
    assert.equal(lines[0][0][0], 32 + 400 / 2);
    assert.deepEqual(lines.map((l) => l.length), [2, 1, 1], "линия рвётся на обрыве и там, где замеров не было");
    assert.deepEqual(gaps.map((g) => [Math.round(g.x), Math.round(g.width)]), [[252, 20], [432, 2]], "обрыв — от последнего ответа до следующего");
    assert.deepEqual(chartGeometry([], 436, 100, 600000).lines, []);
});

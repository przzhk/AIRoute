// Выдуманные данные для снимков и проверки в браузере. Адреса из диапазонов для документации, настоящих здесь нет.
import type { CheckItem, Group, LatencyPoint, LinkEvent, ProxyView, Stats } from "../ipc/types";

export const GROUPS: Group[] = [
    { id: "claude", name: "Claude", hint: "Claude для Windows и claude.ai в браузере", domains: ["claude.ai", "anthropic.com"] },
    { id: "openai", name: "ChatGPT и Codex", hint: "ChatGPT, приложение Codex и chatgpt.com в браузере", domains: ["chatgpt.com", "openai.com"] },
    { id: "antigravity", name: "Antigravity и Gemini", hint: "редактор и агент Google", domains: ["antigravity.google", "gemini.google.com"] },
    { id: "other", name: "Другие ИИ-сервисы", hint: "Всё остальное из списка", domains: ["poe.com"] },
];

const preset = (id: string, name: string, hint: string): Group => ({ id, name, hint, domains: [hint] });
export const PRESETS: Group[] = [
    preset("cursor", "Grok Build", "редактор Cursor (теперь называется Grok Build)"),
    preset("perplexity", "Perplexity", "perplexity.ai"), preset("midjourney", "Midjourney", "midjourney.com"),
    preset("grok", "Grok и xAI", "grok.com"), preset("mistral", "Mistral", "chat.mistral.ai"),
    preset("copilot", "GitHub Copilot", "githubcopilot.com"), preset("elevenlabs", "ElevenLabs", "elevenlabs.io"),
    preset("suno", "Suno", "suno.com"), preset("spotify", "Spotify", "spotify.com"), preset("notion", "Notion AI", "notion.so"),
];

export const PROXIES: ProxyView[] = [
    { id: "p1", name: "Нидерланды", scheme: "vless", display: "nl.example.net:443", active: true },
    { id: "p2", name: "Финляндия", scheme: "socks5", display: "fi.example.net:1080", active: false },
    { id: "p3", name: "Запасной", scheme: "http", display: "203.0.113.80:8080", active: false },
];

export const LONG_PROXIES: ProxyView[] = PROXIES.map((p, i) => i ? p : { ...p, name: "Амстердам, домашний сервер у брата (основной)", display: "very-long-subdomain.amsterdam-home.example.net:443" });

/** Для проверки на прочность: 60 адресов в одной группе и сколько угодно прокси. */
export const manyDomains = (groups: Group[]) => groups.map((g) => (g.id === "claude" || g.id === "other"
    ? { ...g, domains: [...g.domains, ...Array.from({ length: 58 }, (_, i) => `${g.id}-long-subdomain-number-${i + 1}.example-content-delivery.com`)] }
    : g));
export const manyProxies = (n: number): ProxyView[] => Array.from({ length: n }, (_, i) => ({
    id: `p${i + 1}`, name: i === 3 ? "Очень длинное название прокси, который купили для поездки и забыли переименовать" : `Сервер ${i + 1}`,
    scheme: "socks5", display: `proxy-${i + 1}.example.net:1080`, active: i === 0,
}));

export const events = (now: number): LinkEvent[] => [
    { ts: now - 4 * 60_000, kind: "back", text: "Связь с прокси восстановлена" },
    { ts: now - 5 * 60_000, kind: "frozen", text: "Прокси не ответил, Claude и ChatGPT заморожены" },
    { ts: now - 151 * 60_000, kind: "network", text: "Сменилась сеть, страна проверена" },
];

/** Задержка за 10 минут, всегда одна и та же, чтобы снимки можно было сравнивать. */
export const latency = (now: number): LatencyPoint[] =>
    Array.from({ length: 120 }, (_, i) => [now - (119 - i) * 5000, Math.round(84 + 11 * Math.sin(i / 3.1) + 7 * Math.sin(i / 1.7) + (i === 77 ? 70 : 0))]);

// счётчики растут со временем у Claude и ChatGPT: по ним на схеме бегут капсулы
const grown = (now: number, step: number) => (Math.floor(now / 1000) % 100_000) * step;

export const stats = (now: number): Stats => ({
    active: 3, total_up: 4_200_000, total_down: 61_000_000,
    hosts: [
        { host: "claude.ai", up: 2_100_000 + grown(now, 300), down: 33_000_000 + grown(now, 900), conns: 41, errors: 0 },
        { host: "api.anthropic.com", up: 1_400_000, down: 18_000_000, conns: 22, errors: 0 },
        { host: "chatgpt.com", up: 700_000 + grown(now, 200), down: 10_000_000 + grown(now, 700), conns: 17, errors: 1 },
    ],
    log: [
        { ts: now - 3000, host: "claude.ai", via: "Нидерланды", up: 3200, down: 48_000, ms: 82, error: null },
        { ts: now - 9000, host: "chatgpt.com", via: "Нидерланды", up: 900, down: 12_000, ms: 91, error: null },
    ],
});

export const checks = (result: string | null): CheckItem[] => [
    { id: "conn", name: "Прокси отвечает", status: result === "fail" ? "fail" : "ok", text: result === "fail" ? "Нет ответа за 10 секунд" : "Соединение есть", ms: result === "fail" ? null : 84 },
    { id: "country", name: "Страна выхода", status: "ok", text: "NL", ms: null },
    { id: "claude", name: "Claude", status: result === "warn" ? "warn" : "ok", text: result === "warn" ? "Отвечает медленно" : "Открывается", ms: result === "warn" ? 940 : 130 },
    { id: "openai", name: "ChatGPT", status: "ok", text: "Открывается", ms: 164 },
];

//! Все адреса программы: что идёт через прокси и что отклоняется как телеметрия и реклама.
//! Запись покрывает адрес и все его поддомены. Как из списков получаются правила — в route.rs;
//! зачем нужен каждый адрес — в docs/addresses.md (тест следит, чтобы он и этот файл совпадали).
//!
//! Общие для всего интернета адреса (вход, капча, оплата, аналитика тысяч сайтов) сюда не вносятся:
//! PAC не видит, какая страница к ним обратилась.

#[derive(Clone, Debug)]
pub struct Group {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    /// Идут только через прокси.
    pub domains: &'static [&'static str],
    /// Телеметрия и реклама: браузер по PAC несёт их только в релей, а тот отклоняет.
    pub blocked: &'static [&'static str],
    /// Отклоняются только релеем: туда же шлют своё и чужие программы, их PAC не трогает.
    pub blocked_in_relay: &'static [&'static str],
}

/// Набор, в котором отклонять нечего.
const fn plain(id: &'static str, name: &'static str, hint: &'static str, domains: &'static [&'static str]) -> Group {
    Group { id, name, hint, domains, blocked: &[], blocked_in_relay: &[] }
}

const CLAUDE_HINT: &str = if cfg!(target_os = "macos") { "Claude для Mac и claude.ai в браузере" } else { "Claude для Windows и claude.ai в браузере" };

pub const GROUPS: &[Group] = &[
    Group {
        id: "claude",
        name: "Claude",
        hint: CLAUDE_HINT,
        domains: &[
            "anthropic.com", "claude.ai", "claude.com", "claudeusercontent.com", "claudemcpcontent.com",
            "claude.site", "claude.app", "clau.de", "claude.new", "claude.dev", "claudepages.dev",
            // запросы к модели у Claude Desktop через Google Cloud
            "claude.googleapis.com",
        ],
        blocked: &[
            // рамки, внутри которых claude.ai и claude.com грузят рекламные пиксели: без рамки те не запускаются
            "a.claude.ai", "a.claude.com", "a.anthropic.com",
            "a-api.anthropic.com", "a-cdn.anthropic.com",
            "o1158394.ingest.us.sentry.io",
            // общий приёмник замеров Datadog: только принимает, страницы от него не зависят,
            // а напрямую он получил бы настоящий IP рядом с сеансом через прокси
            "browser-intake-us5-datadoghq.com",
        ],
        // журнал Claude Code; тем же адресом чужие серверы шлют свои логи
        blocked_in_relay: &["http-intake.logs.us5.datadoghq.com"],
    },
    Group {
        id: "openai",
        name: "ChatGPT и Codex",
        hint: "ChatGPT, приложение Codex и chatgpt.com в браузере",
        domains: &[
            "openai.com", "chatgpt.com", "oaistatic.com", "oaiusercontent.com", "chatgpt.site", "chatgpt-team.site",
            "openaimerge.com", "chat.com", "sora.com", "openai.org", "appgardenapps.dev",
            // файлы и обновления в чужих облаках: только свои учётные записи, не вся зона
            "openaiassets.blob.core.windows.net",
            "openaiassets.z19.web.core.windows.net",
            "oaisidekickupdates.blob.core.windows.net",
            "openaiapi-site.azureedge.net",
            // похож на аналитику, но через него идёт форма обратной связи
            "o33249.ingest.us.sentry.io",
        ],
        blocked: &[
            "bzr.openai.com", "bzrcdn.openai.com", "api.oaistatsig.com",
            "o33249.ingest.sentry.io",
            // как у Claude: приёмник замеров Datadog
            "browser-intake-datadoghq.com",
        ],
        blocked_in_relay: &[],
    },
    // своих запретов нет: телеметрия Google живёт на тех же адресах, что Play, Android и любой сайт
    plain(
        "antigravity",
        "Antigravity и Gemini",
        "Antigravity, Gemini и AI Studio в браузере, Gemini API",
        &[
            "antigravity.google", "antigravity.google.com", "antigravity-unleash.goog",
            // API, которыми пользуются Antigravity и Gemini
            "cloudcode-pa.googleapis.com",
            "daily-cloudcode-pa.googleapis.com",
            "aicode.googleapis.com",
            "aicode-webchannel.googleapis.com",
            "generativelanguage.googleapis.com",
            "aiplatform.googleapis.com",
            "aiplatform.us.rep.googleapis.com",
            "aiplatform.eu.rep.googleapis.com",
            "businessaicode.googleapis.com",
            "cloudaicompanion.googleapis.com",
            "alkalimakersuiteapplets.pa.googleapis.com",
            // обновления Antigravity
            "antigravity-hub-auto-updater-974169037036.us-central1.run.app",
            "antigravity-ide-auto-updater-974169037036.us-central1.run.app",
            "antigravity-cli-auto-updater-974169037036.us-central1.run.app",
            "antigravity.static.usercontent.goog",
            // Gemini, AI Studio и NotebookLM в браузере
            "gemini.google.com", "gemini.google", "bard.google.com", "aistudio.google.com", "ai.studio",
            "makersuite.google.com", "ai.google.dev", "notebook.google.com", "notebooklm.google.com",
            "notebook.google", "notebooklm.google",
            // к чему обращаются эти страницы
            "alkalimakersuite-pa.clients6.google.com",
            "webchannel-alkalimakersuite-pa.clients6.google.com",
            "alkalicore-pa.clients6.google.com",
            "agenticpermission.pa.clients6.google.com",
            "content-push.googleapis.com",
            "contribution.usercontent.google.com",
            "gemini.gstatic.com",
            "gemini-rrc.static.usercontent.goog",
            "robinfrontend-pa.googleapis.com",
            "speechs3proto2-pa.googleapis.com",
            "speechs3proto2-pa.clients6.google.com",
        ],
    ),
    plain(
        "other",
        "Другие ИИ-сервисы",
        "OpenRouter, Ollama, Hugging Face",
        &[
            "openrouter.ai", "ollama.com", "ollama.ai",
            // хранилище моделей Ollama
            "dd20bb891979d25aebc8bec07b2b3bbc.r2.cloudflarestorage.com",
            "huggingface.co", "hf.co", "hf.space", "huggingface.cloud", "huggingface.com", "huggingface.cn",
            // защита от ботов Hugging Face: проверка должна идти с того же IP, что и сайт
            "de5282c3ca0c.edge.sdk.awswaf.com",
            "de5282c3ca0c.813093c6.us-west-1.token.awswaf.com",
            "de5282c3ca0c.813093c6.us-west-1.captcha.awswaf.com",
        ],
    ),
];

/// Готовые наборы адресов, которые можно включить галочкой.
pub const PRESETS: &[Group] = &[
    Group {
        id: "cursor",
        name: "Grok Build",
        hint: "редактор Grok Build (раньше Cursor)",
        domains: &[
            "cursor.sh", "cursor.com", "cursorapi.com", "cursor-cdn.com", "cursorvm.com", "cursorusercontent.com",
            "agent.cvm.dev",
            // магазин и прежний адрес из собственного списка доменов Cursor
            "cursor-marketplace.com", "cursor.so",
            // после переименования редактор ходит и на адреса xAI
            "spacexsi.com", "grok.com",
            "accounts.x.ai", "auth.x.ai", "auth.grokusercontent.com", "auth.grokipedia.com",
            // состояние служб xAI: редактор спрашивает при каждом запуске
            "status.x.ai",
            // свои корзины в чужих облаках
            "anysphere-binaries.s3.us-east-1.amazonaws.com",
            "agent-stores.s3.us-east-1.amazonaws.com",
            "agent-stores.s3.amazonaws.com",
            "cursor.blob.core.windows.net",
        ],
        blocked: &[
            "metrics.cursor.sh", "ss-gtm.cursor.com",
            // запись сеансов Datadog в окне редактора; тот же адрес запрещён у Claude
            "browser-intake-us5-datadoghq.com",
        ],
        blocked_in_relay: &[],
    },
    plain("perplexity", "Perplexity", "поиск с ИИ", &["perplexity.ai", "perplexity.com", "pplx.ai"]),
    plain("midjourney", "Midjourney", "картинки", &["midjourney.com"]),
    plain("grok", "Grok и xAI", "grok.com, x.ai", &["grok.com", "x.ai", "spacexsi.com", "grokusercontent.com", "grokipedia.com"]),
    plain("mistral", "Mistral", "chat.mistral.ai", &["mistral.ai"]),
    plain("copilot", "GitHub Copilot", "подсказки кода",
        &["githubcopilot.com", "copilot-proxy.githubusercontent.com", "origin-tracker.githubusercontent.com"]),
    plain("elevenlabs", "ElevenLabs", "голос", &["elevenlabs.io", "elevenlabs.com"]),
    plain("suno", "Suno", "музыка", &["suno.com", "suno.ai"]),
    plain("spotify", "Spotify", "музыка", &["spotify.com", "scdn.co", "spotifycdn.com"]),
    plain("notion", "Notion AI", "заметки", &["notion.so", "notion.com", "notion.site", "notionusercontent.com", "notion-static.com"]),
];

/// Адреса бывшего набора «Gemini»: теперь они в группе antigravity, а здесь нужны для переноса старого выбора.
pub const OLD_GEMINI: [&str; 4] = ["gemini.google.com", "aistudio.google.com", "makersuite.google.com", "alkalimakersuite-pa.clients6.google.com"];

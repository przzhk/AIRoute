import antigravity from "../assets/apps/antigravity.svg";
import claude from "../assets/apps/claude.svg";
import cursor from "../assets/apps/cursor.svg";
import elevenlabs from "../assets/apps/elevenlabs.svg";
import gemini from "../assets/apps/gemini.svg";
import copilot from "../assets/apps/github-copilot.svg";
import grok from "../assets/apps/grok.svg";
import midjourney from "../assets/apps/midjourney.svg";
import mistral from "../assets/apps/mistral.svg";
import notion from "../assets/apps/notion.svg";
import openai from "../assets/apps/openai-icon.svg";
import perplexity from "../assets/apps/perplexity.svg";
import spotify from "../assets/apps/spotify.svg";
import suno from "../assets/apps/suno.svg";

/** Встроенные логотипы: для программ, которых нет на компьютере, и для наборов адресов. */
export const BUNDLED: Record<string, string> = {
    claude, chatgpt: openai, openai, antigravity, cursor,
    perplexity, gemini, midjourney, grok, mistral, copilot, elevenlabs, suno, spotify, notion,
};

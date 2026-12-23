import antigravity from "../assets/apps/antigravity.svg";
import chatgpt from "../assets/apps/chatgpt.png";
import claude from "../assets/apps/claude.svg";
import elevenlabs from "../assets/apps/elevenlabs.svg";
import gemini from "../assets/apps/gemini.svg";
import copilot from "../assets/apps/github-copilot.svg";
import grok from "../assets/apps/grok.svg";
import grokBuild from "../assets/apps/grok-build.png";
import midjourney from "../assets/apps/midjourney.svg";
import mistral from "../assets/apps/mistral.svg";
import notion from "../assets/apps/notion.svg";
import openai from "../assets/apps/openai-icon.svg";
import perplexity from "../assets/apps/perplexity.svg";
import spotify from "../assets/apps/spotify.svg";
import suno from "../assets/apps/suno.png";

/** Встроенные логотипы: для программ, которых нет на компьютере, и для наборов адресов. Ключ cursor — это Grok Build. */
export const BUNDLED: Record<string, string> = {
    claude, chatgpt, openai, antigravity, cursor: grokBuild,
    perplexity, gemini, midjourney, grok, mistral, copilot, elevenlabs, suno, spotify, notion,
};

/** Значки, которые уже готовые плитки или круги: белая подложка им не нужна. */
export const SHAPE: Record<string, "tile" | "disc"> = { chatgpt: "tile", cursor: "tile", suno: "disc" };

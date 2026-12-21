import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import antigravity from "./assets/apps/antigravity.svg";
import claude from "./assets/apps/claude.svg";
import cursor from "./assets/apps/cursor.svg";
import elevenlabs from "./assets/apps/elevenlabs.svg";
import gemini from "./assets/apps/gemini.svg";
import copilot from "./assets/apps/github-copilot.svg";
import grok from "./assets/apps/grok.svg";
import midjourney from "./assets/apps/midjourney.svg";
import mistral from "./assets/apps/mistral.svg";
import notion from "./assets/apps/notion.svg";
import openai from "./assets/apps/openai-icon.svg";
import perplexity from "./assets/apps/perplexity.svg";
import spotify from "./assets/apps/spotify.svg";
import suno from "./assets/apps/suno.svg";

/** Встроенные логотипы: для программ, которых нет на компьютере, и для наборов адресов. */
export const BUNDLED: Record<string, string> = {
  claude, chatgpt: openai, openai, antigravity, cursor,
  perplexity, gemini, midjourney, grok, mistral, copilot, elevenlabs, suno, spotify, notion,
};

/** Данные из Rust, которые собираются долго: держим последнюю копию и раздаём её всем экранам. */
function shared<T>(command: string) {
  let cache: Record<string, T> | null = null;
  const subs = new Set<(m: Record<string, T>) => void>();
  const load = (args: Record<string, unknown> = { refresh: false }) =>
    invoke<Record<string, T>>(command, args)
      .then((m) => { cache = { ...cache, ...m }; subs.forEach((f) => f(cache!)); })
      .catch(() => {});
  const use = () => {
    const [value, set] = useState<Record<string, T>>(cache ?? {});
    useEffect(() => {
      subs.add(set);
      if (cache) set(cache); else load();
      return () => { subs.delete(set); };
    }, []);
    return value;
  };
  return { load, use };
}

const icons = shared<string>("get_app_icons");
const installed = shared<boolean>("get_installed_apps");

/** Настоящие значки программ (извлекаются из их exe на этом компьютере). */
export const useAppIcons = icons.use;
/** Какие программы установлены. Пока ответа нет, ключа нет. */
export const useInstalled = installed.use;
export const refreshApps = () => Promise.all([icons.load({ refresh: true }), installed.load()]);

import type { Result, State } from "../api";
import { errText, toast } from "../ui";

export type ViewProps = { st: State; setSt: (s: State) => void };

/** Выполнить действие, обновить состояние и показать сообщения. */
export async function act(p: Promise<Result>, setSt: (s: State) => void) {
  try {
    const r = await p;
    setSt(r.state);
    const msgs = (r.msgs ?? []).filter((m) => !/Codex CLI не найден/i.test(m));
    if (msgs.length) toast(msgs, msgs.some((m) => /не удалось|ошибк|не найден|сначала/i.test(m)) ? "err" : "ok");
    return r;
  } catch (e) {
    toast(errText(e), "err");
    throw e;
  }
}

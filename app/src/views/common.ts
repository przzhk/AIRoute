import type { Result, State } from "../api";
import { errText, toast } from "../ui";

export type ViewProps = { st: State; setSt: (s: State) => void };

/** Выполнить действие, обновить состояние и показать сообщения. */
export async function act(p: Promise<Result>, setSt: (s: State) => void) {
  try {
    const r = await p;
    setSt(r.state);
    if (r.msgs?.length) toast(r.msgs, r.msgs.some((m) => /не удалось|ошибк|не найден|сначала/i.test(m)) ? "err" : "ok");
    return r;
  } catch (e) {
    toast(errText(e), "err");
    throw e;
  }
}

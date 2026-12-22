// Показать сообщение можно из любого места, а рисует их <Toasts />.
export type ToastKind = "ok" | "err";
export type ToastItem = { id: number; text: string; kind: ToastKind };

let push: (t: Omit<ToastItem, "id">) => void = () => {};

/** <Toasts /> называет себя получателем. */
export const onToast = (receive: typeof push) => { push = receive; };

export const toast = (text: string | string[], kind: ToastKind = "ok") =>
    (Array.isArray(text) ? text : [text]).filter(Boolean).forEach((t) => push({ text: t, kind }));

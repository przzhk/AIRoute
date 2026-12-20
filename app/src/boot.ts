// Подключается первым: сообщает программе об ошибках интерфейса и о том, что он загрузился.
import { invoke } from "@tauri-apps/api/core";

const report = (msg: string) => {
  try {
    invoke("ui_error", { msg }).catch(() => {});
  } catch {}
  const el = document.getElementById("boot-error");
  if (el) {
    el.textContent = "Ошибка интерфейса: " + msg;
    el.style.display = "block";
  }
};
window.addEventListener("error", (e) => report(`${e.message} (${e.filename}:${e.lineno})`));
window.addEventListener("unhandledrejection", (e) => report(String((e as PromiseRejectionEvent).reason)));

export const uiReady = () => invoke("ui_ready").catch(() => {});

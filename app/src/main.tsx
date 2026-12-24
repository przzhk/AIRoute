import { uiReady } from "./boot";
import { createRoot } from "react-dom/client";
import { MotionConfig } from "motion/react";
import App from "./windows/App";
import Mini from "./windows/Mini";
import "./styles.css";
import { watchVisibility } from "./lib/visibility";

// В обычном браузере при разработке программы нет: её команды и события изображает src/demo.
// В сборке import.meta.env.DEV ложно, и ни строки из demo в неё не попадает.
if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) (await import("./demo")).installDemo();

const isMini = location.hash === "#mini";
document.documentElement.dataset.window = isMini ? "mini" : "main";
watchVisibility();
// Tauri добавляет в CSP nonce, и без него окно блокирует стили, которые motion вставляет на время ухода элемента.
const nonce = document.querySelector("style")?.nonce || undefined;
createRoot(document.getElementById("root")!).render(<MotionConfig nonce={nonce} reducedMotion="user">{isMini ? <Mini /> : <App />}</MotionConfig>);
requestAnimationFrame(() => uiReady());

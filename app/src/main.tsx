import { uiReady } from "./boot";
import { createRoot } from "react-dom/client";
import { MotionConfig } from "motion/react";
import App from "./windows/App";
import Mini from "./windows/Mini";
import "./styles.css";

const isMini = location.hash === "#mini";
document.documentElement.dataset.window = isMini ? "mini" : "main";
// Tauri добавляет в CSP nonce, и без него окно блокирует стили, которые motion вставляет на время ухода элемента.
const nonce = document.querySelector("style")?.nonce || undefined;
createRoot(document.getElementById("root")!).render(<MotionConfig nonce={nonce}>{isMini ? <Mini /> : <App />}</MotionConfig>);
requestAnimationFrame(() => uiReady());

import { uiReady } from "./boot";
import { createRoot } from "react-dom/client";
import App from "./App";
import Mini from "./Mini";
import "./styles.css";

const isMini = location.hash === "#mini";
document.documentElement.dataset.window = isMini ? "mini" : "main";
createRoot(document.getElementById("root")!).render(isMini ? <Mini /> : <App />);
requestAnimationFrame(() => uiReady());

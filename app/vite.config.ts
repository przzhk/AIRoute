import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { flags } from "./flags-plugin";
export default defineConfig({
  plugins: [react(), flags()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  build: { target: "chrome110", outDir: "dist", emptyOutDir: true },
});

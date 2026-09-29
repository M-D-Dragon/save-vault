import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import path from "node:path";

// Configuration adaptée à Tauri : port fixe, pas d'effacement de l'écran du terminal.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  resolve: { alias: { "@": path.resolve(__dirname, "./src") } },
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
});

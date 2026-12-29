import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Tauri serves the built files from dist; in development it loads the dev server on a fixed
// port (src-tauri/tauri.conf.json). Each window is a page of its own: the main window, the
// Settings window (decision 0047), Mail's compose windows (decision 0075) and its message windows.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    target: "safari26",
    rollupOptions: { input: { main: "index.html", settings: "settings.html", compose: "compose.html", message: "message.html" } },
  },
});

import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// A document's page for the native Mac app (decision 0178): the one page it loads in a web
// view, built by itself so that the app carries nothing else of the web client. The app
// serves the files from its bundle under a scheme of its own, so every address is relative.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  base: "./",
  build: {
    outDir: "dist-document",
    emptyOutDir: true,
    target: "safari26",
    rollupOptions: { input: { document: "document.html" } },
  },
});

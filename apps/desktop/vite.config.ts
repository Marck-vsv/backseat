import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
    // The API only takes requests from the page and from the installed app.
    proxy: {
      "/api": {
        target: process.env.API_URL ?? "http://127.0.0.1:8080",
        ws: true,
        rewrite: (path) => path.replace(/^\/api/, ""),
      },
    },
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    // WebView2 updates itself, so it is always a recent Chromium.
    target: "esnext",
    rollupOptions: { input: ["index.html", "notice.html"] },
  },
});

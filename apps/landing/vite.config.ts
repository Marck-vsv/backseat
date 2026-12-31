import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

const proxy = {
  "/api": {
    target: process.env.API_URL ?? "http://127.0.0.1:8080",
    rewrite: (path: string) => path.replace(/^\/api/, ""),
  },
};

/** On the server, the rooms have the same address as this page. Here they are in `apps/web`. */
const rooms: Plugin = {
  name: "rooms",
  configureServer({ middlewares }) {
    middlewares.use("/join", (request, response) => {
      const web = process.env.WEB_URL ?? "http://127.0.0.1:5173";
      response.writeHead(302, { Location: `${web}/join${request.url}` }).end();
    });
  },
};

export default defineConfig({
  plugins: [react(), rooms],
  // Not `assets`, which belongs to `apps/web`.
  build: { assetsDir: "landing" },
  server: { host: "127.0.0.1", port: 5174, strictPort: true, proxy },
  preview: { host: "127.0.0.1", port: 5174, strictPort: true, proxy },
});

// Starts the real server in containers on this PC, runs the end-to-end tests against it, and
// removes it. Usage: npm run e2e:server [-- app]
// `app` tests the Windows app instead of the page. DOCKER_CONTEXT chooses the Docker.
import { execFileSync, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { localAddress } from "./dev.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));
const secret = () => randomBytes(32).toString("hex");
const certificate = "target/e2e/root.crt";
const env = {
  ...process.env,
  DOMAIN: "localhost",
  PUBLIC_IP: await localAddress(),
  POSTGRES_PASSWORD: secret(),
  LIVEKIT_API_SECRET: secret(),
  COMPOSE_FILE: ["infra/compose.yml", "infra/compose.local.yml"].join(";"),
  COMPOSE_PATH_SEPARATOR: ";",
  E2E_SERVER: "https://localhost:8443",
  E2E_API: "http://127.0.0.1:8090",
  // The certificate authority that Caddy creates for `localhost`: one for Node, one for Rust.
  NODE_EXTRA_CA_CERTS: certificate,
  SSL_CERT_FILE: `${root}${certificate}`,
};
const compose = (...args) =>
  execFileSync("docker", ["compose", ...args], { cwd: root, env, stdio: ["ignore", "ignore", "inherit"] });

const tests = process.argv[2] === "app"
  ? ["apps/desktop/e2e/transmit.test.ts"]
  : ["apps/web/e2e/watch.test.ts", "apps/web/e2e/server.test.ts"];
mkdirSync(`${root}target/e2e`, { recursive: true });
try {
  compose("--progress", "quiet", "up", "--build", "--wait");
  compose("cp", "web:/data/caddy/pki/authorities/local/root.crt", certificate);
  // One at a time: server.test.ts restarts the API.
  const args = ["--test", "--test-concurrency=1", ...tests];
  process.exitCode = spawnSync(process.execPath, args, { cwd: root, env, stdio: "inherit" }).status ?? 1;
} finally {
  compose("--progress", "quiet", "down", "--volumes");
}

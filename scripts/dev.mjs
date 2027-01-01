// Starts everything the web page needs on this PC: LiveKit, the API and the page itself.
// Usage: npm run dev
// PORT_OFFSET moves every port, to run a second set at the same time.
import { spawn } from "node:child_process";
import { createSocket } from "node:dgram";
import { once } from "node:events";
import { existsSync } from "node:fs";
import { connect } from "node:net";
import { fileURLToPath } from "node:url";

const root = new URL("..", import.meta.url);
const path = (relative) => fileURLToPath(new URL(relative, root));
const livekit = path("prototypes/video-probe/.tools/livekit-server/livekit-server.exe");

const OFFSET = Number(process.env.PORT_OFFSET ?? 0);
const PORTS = { database: 5433, livekit: 7880 + OFFSET, api: 8080 + OFFSET, web: 5173 + OFFSET, landing: 5174 + OFFSET, metrics: 9091 + OFFSET };
/** Set by scripts/e2e-server.mjs, which has already started everything in containers. */
const SERVER = process.env.E2E_SERVER;
export const WEB_URL = SERVER ?? `http://127.0.0.1:${PORTS.web}`;
export const API_URL = process.env.E2E_API ?? `http://127.0.0.1:${PORTS.api}`;

function isOpen(port) {
  return new Promise((resolve) => {
    const socket = connect(port, "127.0.0.1", () => resolve(true) || socket.destroy());
    socket.on("error", () => resolve(false));
  });
}

/** The native LiveKit client does not connect media through 127.0.0.1. */
export async function localAddress() {
  const socket = createSocket("udp4");
  socket.connect(9, "192.0.2.1");
  await once(socket, "connect");
  const { address } = socket.address();
  socket.close();
  return address;
}

async function waitFor(name, process) {
  while (!(await isOpen(PORTS[name]))) {
    if (process.exitCode !== null) throw new Error(`${name} did not start`);
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
}

/** `webCommand` is `dev`, or `preview` to serve what `npm run build` made, without the landing. */
export async function startServices(webCommand) {
  if (SERVER) return () => {};
  if (!(await isOpen(PORTS.database))) {
    throw new Error("the test database is down: docker compose -f infra/compose.dev.yml up -d");
  }
  if (!existsSync(livekit)) throw new Error(`${livekit} is missing`);
  const pages = webCommand === "dev" ? ["web", "landing"] : ["web"];
  for (const name of ["livekit", "api", "metrics", ...pages]) {
    if (await isOpen(PORTS[name])) throw new Error(`port ${PORTS[name]} (${name}) is in use`);
  }
  const running = [];
  const stop = () => running.forEach((process) => process.kill());
  const start = async (name, command, args, options) => {
    const process = spawn(command, args, { cwd: root, stdio: ["ignore", "ignore", "inherit"], ...options });
    running.push(process);
    await waitFor(name, process);
  };
  try {
    // Its own directory, because Windows does not replace a program that is running.
    const build = spawn("cargo", ["build", "-q", "-p", "backseat-api", "--target-dir", "target/services"], { cwd: root, stdio: "inherit" });
    const [code] = await once(build, "exit");
    if (code !== 0) throw new Error("the API did not compile");
    const address = await localAddress();
    const config = `port: ${PORTS.livekit}
bind_addresses: [127.0.0.1]
rtc: { tcp_port: 0, udp_port: ${PORTS.livekit + 2}, ips: { includes: [${address}/32] } }`;
    const livekitArgs = ["--dev", "--node-ip", address, "--config-body", config];
    await Promise.all([
      start("livekit", livekit, livekitArgs, { stdio: "ignore" }),
      start("api", path("target/services/debug/backseat-api.exe"), [], {
        env: {
          DATABASE_URL: `postgres://backseat:backseat@127.0.0.1:${PORTS.database}/backseat`,
          ...process.env,
          LISTEN: `127.0.0.1:${PORTS.api}`,
          METRICS_LISTEN: `127.0.0.1:${PORTS.metrics}`,
          LIVEKIT_URL: `ws://127.0.0.1:${PORTS.livekit}`,
          LIVEKIT_API_URL: `http://127.0.0.1:${PORTS.livekit}`,
          LIVEKIT_API_KEY: "devkey",
          LIVEKIT_API_SECRET: "secret",
        },
      }),
      ...pages.map((name) =>
        start(name, process.execPath, [path("node_modules/vite/bin/vite.js"), webCommand, "--port", String(PORTS[name])], {
          cwd: path(`apps/${name}`),
          env: { ...process.env, API_URL, WEB_URL },
        }),
      ),
    ]);
  } catch (error) {
    stop();
    throw error;
  }
  return stop;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const stop = await startServices("dev").catch((error) => {
    console.error(`error: ${error.message}`);
    process.exit(1);
  });
  process.on("SIGINT", () => {
    stop();
    process.exit();
  });
  console.log(`Rooms: ${WEB_URL}\nLanding: http://127.0.0.1:${PORTS.landing}\nStop with Ctrl+C`);
}

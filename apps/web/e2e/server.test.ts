// What only the real server has: proxy, TURN, logs, restarts and backups.
// Started by scripts/e2e-server.mjs, which also needs the release build of video-probe.
import assert from "node:assert/strict";
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { generateKeyPairSync } from "node:crypto";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import { type Browser, chromium } from "playwright";

import { API_URL, WEB_URL } from "../../../scripts/dev.mjs";

const probe = fileURLToPath(new URL("../../../target/release/video-probe.exe", import.meta.url));
const LAN = process.env.PUBLIC_IP;

let browser: Browser;
let transmitter: ChildProcess;
let link: string;

const compose = (...args: string[]) => execFileSync("docker", ["compose", ...args], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
const sql = (query: string) => compose("exec", "-T", "postgres", "psql", "-U", "backseat", "-Atc", query).trim();

before(async () => {
  const args = ["sala", "--padrao", "--nome", "Ana", "--segundos", "60", "--api", API_URL, "--web", WEB_URL];
  if (process.env.E2E_GPU) args.push("--placa", process.env.E2E_GPU);
  transmitter = spawn(probe, args);
  link = await new Promise<string>((resolve, reject) => {
    let output = "";
    const read = (chunk: Buffer) => {
      output += chunk;
      const found = /Assista em (\S+)/.exec(output)?.[1];
      if (found) resolve(found);
    };
    transmitter.stdout?.on("data", read);
    transmitter.stderr?.on("data", read);
    transmitter.on("exit", () => reject(new Error(output)));
  });
  // LiveKit always tells clients to use port 443 for TURN, which here is only on this address.
  const flags = [`--host-resolver-rules=MAP turn.localhost ${LAN}`, "--ignore-certificate-errors"];
  browser = await chromium.launch({ channel: "chrome", args: flags });
});

after(async () => {
  await browser?.close();
  transmitter?.kill();
  // The last test stops them, and other files need them.
  compose("up", "--wait", "--no-recreate");
});

/** Watches with nothing but one kind of TURN, as in a network that blocks the rest. */
async function watchThrough(scheme: string) {
  const context = await browser.newContext({ locale: "pt-BR", ignoreHTTPSErrors: true });
  await context.addInitScript((scheme) => {
    const connections: RTCPeerConnection[] = [];
    const only = (configuration: RTCConfiguration = {}): RTCConfiguration => ({
      ...configuration,
      iceTransportPolicy: "relay",
      iceServers: (configuration.iceServers ?? [])
        .map((server) => ({ ...server, urls: [server.urls].flat().filter((url) => url.startsWith(scheme)) }))
        .filter((server) => server.urls.length),
    });
    window.RTCPeerConnection = class extends RTCPeerConnection {
      constructor(configuration?: RTCConfiguration) {
        super(only(configuration));
        connections.push(this);
      }
      override setConfiguration(configuration?: RTCConfiguration) {
        super.setConfiguration(only(configuration));
      }
    };
    Object.assign(window, { connections });
  }, scheme);
  const page = await context.newPage();
  const problems: string[] = [];
  page.on("console", (message) => message.type() === "error" && problems.push(message.text()));
  await page.goto(link);
  await page.getByLabel("Seu nome").fill("Bia");
  await page.getByRole("button", { name: "Entrar na sala" }).click();
  await page.waitForFunction(() => (document.querySelector("video")?.videoWidth ?? 0) > 0, undefined, { timeout: 20_000 });
  const frames = () => page.locator("video").evaluate((video: HTMLVideoElement) => video.getVideoPlaybackQuality().totalVideoFrames);
  const start = await frames();
  await page.waitForTimeout(2000);
  const seen = (await frames()) - start;
  const routes = await page.evaluate(async () => {
    const found: string[] = [];
    for (const connection of (window as unknown as { connections: RTCPeerConnection[] }).connections) {
      const stats = await connection.getStats();
      for (const pair of stats.values()) {
        if (pair.type !== "candidate-pair" || !pair.nominated || pair.state !== "succeeded") continue;
        found.push(stats.get(pair.localCandidateId).relayProtocol);
      }
    }
    return found;
  });
  await context.close();
  return { seen, routes: [...new Set(routes)], problems };
}

for (const [scheme, route] of [["turn:", "udp"], ["turns:", "tls"]] as const) {
  test(`watches with only ${scheme} on port 443`, async () => {
    const { seen, routes, problems } = await watchThrough(scheme);
    assert.deepEqual(routes, [route]);
    assert.ok(seen > 60, `only ${seen} frames in two seconds`);
    assert.deepEqual(problems, []);
  });
}

test("gives the numbers only from the inside", async () => {
  const read = (address: string) => compose("exec", "-T", "api", "wget", "-q", "-O", "-", `http://${address}/metrics`);
  const api = read("backseat-api:9091");
  assert.match(api, /^backseat_rooms_open [1-9]/m);
  assert.match(api, /^backseat_streams_active [1-9]/m);
  assert.match(read("livekit:6789"), /^livekit_/m);
  assert.equal((await fetch(`${WEB_URL}/api/metrics`)).status, 404);
  assert.doesNotMatch(await (await fetch(`${WEB_URL}/metrics`)).text(), /backseat_|livekit_/);
});

test("serves the page at any code, and keeps the inside closed", async () => {
  const page = await fetch(`${WEB_URL}/join/K7M2-QP9X`);
  assert.equal(page.status, 200);
  assert.match(await page.text(), /<div id="root">/);
  assert.equal(page.headers.get("cache-control"), "no-cache");
  assert.equal(page.headers.get("referrer-policy"), "no-referrer");
  assert.match(page.headers.get("content-security-policy") ?? "", /frame-ancestors 'none'/);
  assert.equal((await fetch(`${WEB_URL}/assets/nope.js`)).status, 404);
  const admin = await fetch(`${WEB_URL}/twirp/livekit.RoomService/ListRooms`, { method: "POST", body: "{}" });
  assert.equal(admin.status, 405);
});

test("serves the landing at the root, which leads to a room", async () => {
  assert.match((await fetch(`${WEB_URL}/`)).headers.get("cache-control") ?? "", /no-cache/);
  assert.equal((await fetch(`${WEB_URL}/landing/nope.js`)).status, 404);
  const context = await browser.newContext({ locale: "pt-BR", ignoreHTTPSErrors: true });
  const page = await context.newPage();
  const problems: string[] = [];
  page.on("console", (message) => message.type() === "error" && problems.push(message.text()));
  await page.goto(WEB_URL);
  await page.getByRole("link", { name: "Baixar para Windows" }).first().click();
  await page.waitForURL(`${WEB_URL}/download`);
  assert.equal(await page.getByRole("link", { name: "Baixar para Windows" }).getAttribute("href"), "/api/download");
  await page.getByRole("link", { name: "Entrar numa sala" }).click();
  const field = page.getByLabel("Link ou código da sala");
  await field.fill("oi");
  await field.press("Enter");
  await page.getByText("Cole o link da sala.").waitFor();
  await field.fill(link);
  await field.press("Enter");
  await page.waitForURL(link);
  await page.getByLabel("Seu nome").waitFor();
  assert.deepEqual(problems, []);
  await context.close();
});

const publicKey = () => {
  const { publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
  return publicKey.export({ format: "der", type: "spki" }).subarray(-65).toString("base64");
};
const post = (path: string, body: object, headers = {}) =>
  fetch(`${WEB_URL}/api${path}`, {
    method: "POST",
    headers: { "Content-Type": "application/json", ...headers },
    body: JSON.stringify(body),
  });
const join = (code: string, headers = {}) =>
  post("/rooms/join", { code, name: "Bia", public_key: publicKey(), client: "browser" }, headers);

test("offers a version of the app, and stops at once when it is held", async () => {
  const release = (...args: string[]) => compose("exec", "-T", "api", "backseat-api", "release", ...args);
  const status = async () => (await fetch(`${WEB_URL}/api/updates/0.0.1`)).status;
  const download = () => fetch(`${WEB_URL}/api/download`, { redirect: "manual" });
  assert.equal(await status(), 204);
  assert.equal((await download()).status, 404);
  const comment = "trusted comment: timestamp:1\tfile:setup.exe\tversion:0.0.2\n";
  release("add", "0.0.2", "https://example.com/setup.exe", Buffer.from(comment).toString("base64"));
  assert.equal(await status(), 200);
  assert.equal((await download()).headers.get("location"), "https://example.com/setup.exe");
  assert.match(release("hold", "0.0.2"), /0\.0\.2\theld/);
  assert.equal(await status(), 204);
  assert.equal((await download()).status, 404);
});

test("a restart keeps the rooms, and the backup restores", async () => {
  const created = await post("/rooms", { name: "Ana", public_key: publicKey() });
  const { code } = (await created.json()) as { code: string };
  compose("restart", "api");
  compose("up", "--wait", "--no-recreate");
  assert.equal((await join(code)).status, 200);

  const rooms = "SELECT count(*), max(code) FROM rooms";
  const before = sql(rooms);
  assert.notEqual(before, "0|");
  compose("exec", "-T", "backup", "pg_dump", "-Fc", "-f", "/backups/test.dump");
  sql("DROP TABLE rooms");
  compose("exec", "-T", "backup", "pg_restore", "--clean", "--if-exists", "-d", "backseat", "/backups/test.dump");
  assert.equal(sql(rooms), before);
  assert.match(compose("exec", "-T", "backup", "ls", "/backups"), /backseat-\d{4}-\d\d-\d\d\.dump\n/);
});

test("inventing X-Forwarded-For does not get around the limit", async () => {
  const statuses = [];
  for (let at = 1; at <= 11; at++) {
    statuses.push((await join("0000-0000", { "X-Forwarded-For": `9.9.9.${at}` })).status);
  }
  assert.deepEqual(statuses, [...Array(10).fill(404), 429]);
});

test("no log has a room code or a token, even when something fails", async () => {
  compose("stop", "api", "livekit");
  assert.equal((await fetch(`${WEB_URL}/api/health`)).status, 502);
  const secret = "SECRET-TOKEN";
  const signal = await fetch(`${WEB_URL}/rtc?access_token=${secret}`, { headers: { Referer: link } });
  assert.equal(signal.status, 502);
  const logs = compose("logs", "--no-color");
  assert.match(logs, /http\.log\.error/);
  const code = new URL(link).pathname.replace("/join/", "");
  for (const private_ of [secret, "access_token", code, code.replace("-", "")]) {
    assert.ok(!logs.includes(private_), `found ${private_}`);
  }
});

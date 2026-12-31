// Installs an old version of the app, which updates itself to a new one. Both are signed with a
// key that only exists here, and have another name, so the Backseat of this PC is left alone.
// Needs Windows, the test database, LiveKit and `npm run build`. It transmits the screen to a
// local room for a moment. E2E_REUSE=1 skips building, for when only this file changed.
import assert from "node:assert/strict";
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import { type Browser, chromium, type Page } from "playwright";

import { startServices, WEB_URL } from "../../../scripts/dev.mjs";

const [OLD, NEW] = ["0.0.1", "0.0.2"];
const NAME = "Backseat Teste";
const PROGRAM = "backseat-test";
const IDENTIFIER = "io.github.marck-vsv.backseat-test";
const DEBUG_PORT = 9334;
const DATABASE_URL = process.env.DATABASE_URL ?? "postgres://backseat:backseat@127.0.0.1:5433/backseat";

const path = (relative: string) => fileURLToPath(new URL(`../../../${relative}`, import.meta.url));
const local = process.env.LOCALAPPDATA ?? "";
const installed = join(local, NAME, `${PROGRAM}.exe`);
const uninstaller = join(local, NAME, "uninstall.exe");
const shots = path("target/e2e/");
const temporary = mkdtempSync(join(tmpdir(), "backseat-update-"));

let stop: () => void;
let files: Server;
let inside: Browser | undefined;
let program: ChildProcess | undefined;
let app: Page;
/** What the server of installers sends. */
let served: Buffer;
let installer: Buffer;

const tauri = (args: string[], env: NodeJS.ProcessEnv = {}) =>
  execFileSync(process.execPath, [path("node_modules/@tauri-apps/cli/tauri.js"), ...args], {
    cwd: path("apps/desktop"),
    env: { ...process.env, CI: "true", ...env },
    stdio: ["ignore", "ignore", "pipe"],
  });

const release = (...args: string[]) =>
  execFileSync(path("target/services/debug/backseat-api.exe"), ["release", ...args], {
    env: { ...process.env, DATABASE_URL },
    encoding: "utf8",
  });

const setup = (version: string) =>
  path(`target/release/bundle/nsis/${NAME}_${version}_x64-setup.exe`);

function build(version: string, key: string) {
  const config = join(temporary, `${version}.json`);
  const settings = {
    productName: NAME,
    mainBinaryName: PROGRAM,
    identifier: IDENTIFIER,
    version,
    plugins: {
      updater: { pubkey: readFileSync(`${key}.pub`, "utf8"), dangerousInsecureTransportProtocol: true },
      "deep-link": { desktop: { schemes: [PROGRAM] } },
    },
  };
  writeFileSync(config, JSON.stringify(settings));
  tauri(["build", "--config", config], {
    VITE_SERVER: WEB_URL,
    TAURI_SIGNING_PRIVATE_KEY: readFileSync(key, "utf8"),
    TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "test",
  });
}

before(async () => {
  assert.ok(!existsSync(installed), `${installed} is from a test that did not end: uninstall it`);
  mkdirSync(shots, { recursive: true });
  const [old, newer] = [OLD, NEW].map(setup);
  if (!process.env.E2E_REUSE) {
    const key = join(temporary, "test.key");
    tauri(["signer", "generate", "--password", "test", "--write-keys", key]);
    for (const version of [OLD, NEW]) build(version, key);
  }
  installer = readFileSync(newer);
  execFileSync(old, ["/S"]);
  assert.equal(installedVersion(), OLD);

  stop = await startServices("preview");
  files = createServer((_, response) => response.end(served)).listen(0, "127.0.0.1");
  await new Promise((resolve) => files.once("listening", resolve));
  const { port } = files.address() as AddressInfo;
  const signature = readFileSync(`${newer}.sig`, "utf8");
  release("add", NEW, `http://127.0.0.1:${port}/setup.exe`, signature);
  release("resume", NEW);
  await open();
});

after(async () => {
  await inside?.close().catch(() => {});
  if (existsSync(uninstaller)) {
    kill();
    execFileSync(uninstaller, ["/S"]);
    await until(() => !existsSync(installed));
  }
  stop?.();
  files?.close();
  for (const folder of [temporary, join(local, IDENTIFIER)]) {
    rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  }
});

function kill() {
  try {
    execFileSync("taskkill", ["/F", "/T", "/IM", `${PROGRAM}.exe`], { stdio: "ignore" });
  } catch {
    // It was not running.
  }
}

function powershell(command: string): string {
  return execFileSync("powershell", ["-NoProfile", "-Command", command], { encoding: "utf8" }).trim();
}

function installedVersion(): string {
  return powershell(`(Get-Item '${installed}').VersionInfo.ProductVersion`);
}

async function until(ready: () => boolean | Promise<boolean>, limit = 30_000) {
  for (const end = Date.now() + limit; !(await ready()); ) {
    if (Date.now() > end) throw new Error(`waited too long for ${ready}`);
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
}

async function open() {
  program = spawn(installed, {
    env: {
      ...process.env,
      WEBVIEW2_USER_DATA_FOLDER: join(temporary, "data"),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${DEBUG_PORT} --lang=pt-BR`,
    },
  });
  await until(async () => {
    inside = await chromium.connectOverCDP(`http://127.0.0.1:${DEBUG_PORT}`).catch(() => undefined);
    return !!inside;
  });
  // The hidden window that warms the video up is not this one.
  const find = () => inside?.contexts()[0]?.pages().find((page) => page.url() === "http://tauri.localhost/");
  await until(() => !!find());
  app = find()!;
}

const button = (name: string) => app.getByRole("button", { name, exact: true });
const install = () =>
  app.evaluate(() =>
    (window as unknown as { __TAURI_INTERNALS__: { invoke(name: string): Promise<unknown> } })
      .__TAURI_INTERNALS__.invoke("download_update")
      .then(() => "downloaded", (problem: unknown) => problem),
  );

test("says that there is a new version when it opens", async () => {
  await button(`Atualizar para a ${NEW}`).waitFor();
  await app.screenshot({ path: `${shots}update-bar.png` });
  await app.getByLabel("Seu nome na sala").fill("Duda");
  await button("Ajustes").click();
  await app.getByText(`A versão ${NEW} saiu. O app fecha`).waitFor();
  await app.screenshot({ path: `${shots}update-found.png` });
});

test("keeps looking while it is open", async () => {
  release("hold", NEW);
  await app.clock.install();
  await app.reload();
  await app.getByLabel("Seu nome na sala").fill("Duda");
  await app.waitForTimeout(500);
  const offer = button(`Atualizar para a ${NEW}`);
  assert.equal(await offer.count(), 0);
  release("resume", NEW);
  await app.clock.fastForward("03:00");
  await offer.waitFor();
  release("hold", NEW);
  await app.clock.fastForward("03:00");
  await offer.waitFor({ state: "detached" });
  release("resume", NEW);
  await app.clock.fastForward("03:00");
  await offer.waitFor();
  await button("Ajustes").click();
});

test("does not install a version held after it was found", async () => {
  release("hold", NEW);
  await button("Atualizar agora").click();
  await app.getByText("Você já tem a versão mais nova.").waitFor();
  await app.screenshot({ path: `${shots}update-newest.png` });
  release("resume", NEW);
  await button("Procurar atualização").click();
  await app.getByText(`A versão ${NEW} saiu.`).waitFor();
});

test("refuses an installer that is not the signed one", async () => {
  served = Buffer.from(installer);
  served[served.length - 1] ^= 1;
  await button("Atualizar agora").click();
  await app.getByText("Não foi possível instalar.").waitFor();
  await button("Procurar atualização").click();
  await button("Atualizar agora").waitFor();
  await button("Fechar").last().click();
  // The bar has to say it too.
  await button(`Atualizar para a ${NEW}`).click();
  await app.getByText("Não foi possível instalar.").waitFor();
  assert.equal(await button(`Atualizar para a ${NEW}`).count(), 0);
  assert.equal(installedVersion(), OLD);
  served = installer;
  await button("Ajustes").click();
  await button("Procurar atualização").click();
  await app.getByText(`A versão ${NEW} saiu.`).waitFor();
  await button("Fechar").last().click();
});

test("does not update while transmitting, not even paused", async () => {
  await button("Criar sala").click();
  await button(`Atualizar para a ${NEW}`).waitFor();
  await button("Transmitir tela").waitFor();
  await app.screenshot({ path: `${shots}update-bar-room.png` });
  await button("Transmitir tela").click();
  await button("Sem som").click();
  await button("Começar a transmitir").click();
  await app.getByText("Você está transmitindo").waitFor();
  await button("Ajustes").click();
  await app.getByText("Pare de transmitir para atualizar.").waitFor();
  assert.equal(await button("Atualizar agora").isDisabled(), true);
  assert.equal(await app.getByText(`Atualizar para a ${NEW}`).count(), 0);
  await app.screenshot({ path: `${shots}update-transmitting.png` });
  // The other side refuses too.
  assert.equal(await install(), "transmitting");
  await button("Fechar").last().click();
  await button("Pausar").click();
  await app.getByText("Transmissão pausada").waitFor();
  assert.equal(await install(), "transmitting");
  await button("Parar").click();
  await app.getByText("Transmissão encerrada").waitFor();
});

test("updates, opens again, and keeps the preferences", async () => {
  assert.equal(program?.exitCode, null);
  const { pid } = program!;
  await button(`Atualizar para a ${NEW}`).click();
  await until(() => program?.exitCode !== null, 60_000);
  assert.equal(program?.exitCode, 0);
  await until(() => existsSync(installed) && installedVersion() === NEW, 60_000);
  const running = () => powershell(`(Get-Process '${PROGRAM}' -ErrorAction SilentlyContinue).Id`);
  await until(() => running() !== "" && running() !== String(pid));

  // The installer opened it without the door that this test uses.
  await inside?.close().catch(() => {});
  kill();
  await open();
  assert.equal(await app.getByLabel("Seu nome na sala").inputValue(), "Duda");
  await button("Ajustes").click();
  await app.getByText(`Versão ${NEW}`).waitFor();
  await button("Procurar atualização").click();
  await app.getByText("Você já tem a versão mais nova.").waitFor();
  await app.screenshot({ path: `${shots}update-done.png` });
});

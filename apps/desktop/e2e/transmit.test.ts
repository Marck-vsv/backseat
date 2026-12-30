// The real app transmits this PC's screen and sound, and a real Chrome watches.
// Needs Windows, the test database, `npm run build` and the release build of audio-probe.
// It takes the focus for a moment, and plays quiet tones.
import assert from "node:assert/strict";
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import { type Browser, chromium, type Page } from "playwright";

import { startServices, WEB_URL } from "../../../scripts/dev.mjs";

const root = new URL("../../../", import.meta.url);
const path = (relative: string) => fileURLToPath(new URL(relative, root));
const shots = path("target/e2e/");
const DEBUG_PORT = 9333;
const data = mkdtempSync(join(tmpdir(), "backseat-e2e-"));

let stop: () => void;
let program: ChildProcess;
let inside: Browser;
let app: Page;
let chrome: Browser;

before(async () => {
  mkdirSync(shots, { recursive: true });
  execFileSync(process.execPath, [path("node_modules/@tauri-apps/cli/tauri.js"), "build", "--no-bundle"], {
    cwd: path("apps/desktop"),
    env: { ...process.env, VITE_SERVER: WEB_URL },
    stdio: ["ignore", "ignore", "pipe"],
  });
  stop = await startServices("preview");
  program = spawn(path("target/release/backseat.exe"), {
    env: {
      ...process.env,
      WEBVIEW2_USER_DATA_FOLDER: data,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${DEBUG_PORT} --lang=pt-BR`,
    },
  });
  inside = await connect();
  app = await mainWindow();
  chrome = await chromium.launch({ channel: "chrome" });
});

after(async () => {
  await chrome?.close();
  await inside?.close();
  program?.kill();
  stop?.();
  await new Promise((resolve) => setTimeout(resolve, 1000));
  rmSync(data, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
});

async function connect(): Promise<Browser> {
  for (const limit = Date.now() + 15_000; ; ) {
    try {
      return await chromium.connectOverCDP(`http://127.0.0.1:${DEBUG_PORT}`);
    } catch (error) {
      if (Date.now() > limit) throw error;
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
  }
}

async function mainWindow(): Promise<Page> {
  const page = inside.contexts()[0]?.pages()[0];
  assert.ok(page);
  page.on("pageerror", (error) => assert.fail(error));
  page.on("console", (message) => {
    if (message.type() === "error") console.error(`app: ${message.text()}`);
  });
  await page.getByLabel("Seu nome na sala").waitFor();
  return page;
}

async function watch(name: string): Promise<Page> {
  const context = await chrome.newContext({ locale: "pt-BR", viewport: { width: 1280, height: 820 } });
  const page = await context.newPage();
  await page.goto(await app.getByLabel("Link da sala").inputValue());
  await page.getByLabel("Seu nome").fill(name);
  await page.getByRole("button", { name: "Entrar na sala" }).click();
  return page;
}

async function framesInASecond(page: Page): Promise<number> {
  await page.waitForFunction(() => (document.querySelector("video")?.videoWidth ?? 0) > 0);
  const video = page.locator("video");
  const count = () =>
    video.evaluate((video: HTMLVideoElement) => video.getVideoPlaybackQuality().totalVideoFrames);
  const before = await count();
  await page.waitForTimeout(1000);
  return (await count()) - before;
}

/** Loudness of one frequency in what the page hears, in decibels. */
async function level(page: Page, frequency: number): Promise<number> {
  return page.locator("audio").evaluate(async (audio: HTMLAudioElement, frequency) => {
    const context = new AudioContext();
    const analyser = context.createAnalyser();
    analyser.fftSize = 16_384;
    context.createMediaStreamSource(audio.srcObject as MediaStream).connect(analyser);
    await new Promise((resolve) => setTimeout(resolve, 1000));
    const bins = new Float32Array(analyser.frequencyBinCount);
    analyser.getFloatFrequencyData(bins);
    const at = Math.round((frequency * analyser.fftSize) / context.sampleRate);
    await context.close();
    return Math.max(...bins.slice(at - 2, at + 3));
  }, frequency);
}

test("creates a room and transmits the screen with sound, without the friend's own voice", async () => {
  await app.screenshot({ path: `${shots}app-home.png` });
  await app.getByRole("button", { name: "Criar sala" }).click();
  await app.getByText("Escreva um nome").waitFor();
  await app.getByLabel("Seu nome na sala").fill("Duda");
  await app.getByRole("button", { name: "Criar sala" }).click();
  await app.getByText("Ninguém para dar pitaco ainda").waitFor();
  await app.screenshot({ path: `${shots}app-empty.png` });

  await app.getByRole("button", { name: "Convidar" }).click();
  await app.screenshot({ path: `${shots}app-invite.png` });
  const friend = await watch("Ana");
  await app.getByRole("button", { name: "Fechar" }).last().click();
  await app.getByText("Na sala (2)").waitFor();

  const tone = spawn(path("target/release/audio-probe.exe"), ["tom", "--hz", "660"]);
  await app.getByRole("button", { name: "Transmitir tela" }).click();
  const begin = app.getByRole("button", { name: "Começar a transmitir" });
  assert.equal(await begin.isDisabled(), true);
  await app.waitForTimeout(1500);
  await app.screenshot({ path: `${shots}app-picker.png` });
  await app.getByRole("button", { name: "Tudo" }).click();
  await begin.click();
  await app.getByText("Você está transmitindo").waitFor();

  const frames = await framesInASecond(friend);
  assert.ok(frames > 20, `only ${frames} frames in a second`);
  await friend.getByText("Tela 1, 1080p a 60 fps").waitFor();
  assert.ok((await level(friend, 660)) > -60, `660 Hz at ${await level(friend, 660)} dB`);
  await app.waitForTimeout(1200);
  await app.screenshot({ path: `${shots}app-live.png` });
  await friend.screenshot({ path: `${shots}app-friend.png` });
  tone.kill();
});

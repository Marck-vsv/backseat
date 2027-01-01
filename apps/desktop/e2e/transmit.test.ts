// The real app transmits this PC's screen and sound, and a real Chrome watches.
// Needs Windows, the test database, `npm run build` and the release build of both probes.
// It takes the focus for a moment, and plays quiet tones.
import assert from "node:assert/strict";
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import { type Browser, chromium, type Page } from "playwright";

import { API_URL, startServices, WEB_URL } from "../../../scripts/dev.mjs";

const root = new URL("../../../", import.meta.url);
const path = (relative: string) => fileURLToPath(new URL(relative, root));
const shots = path("target/e2e/");
const executable = path("target/release/backseat.exe");
const DEBUG_PORT = 9333;
const data = mkdtempSync(join(tmpdir(), "backseat-e2e-"));

let stop: () => void;
let program: ChildProcess;
let inside: Browser;
let app: Page;
let chrome: Browser;
let friend: Page;
let tone: ChildProcess | undefined;
let transmitter: ChildProcess | undefined;
let game: ChildProcess | undefined;

before(async () => {
  mkdirSync(shots, { recursive: true });
  execFileSync(process.execPath, [path("node_modules/@tauri-apps/cli/tauri.js"), "build", "--no-bundle"], {
    cwd: path("apps/desktop"),
    env: { ...process.env, VITE_SERVER: WEB_URL },
    stdio: ["ignore", "ignore", "pipe"],
  });
  stop = await startServices("preview");
  const flags = [`--remote-debugging-port=${DEBUG_PORT}`, "--lang=pt-BR"];
  if (process.env.E2E_SERVER) flags.push("--ignore-certificate-errors");
  program = spawn(executable, {
    env: {
      ...process.env,
      WEBVIEW2_USER_DATA_FOLDER: data,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: flags.join(" "),
    },
  });
  inside = await connect();
  app = await mainWindow();
  chrome = await chromium.launch({ channel: "chrome" });
});

after(async () => {
  tone?.kill();
  game?.kill();
  transmitter?.kill();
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
  // Another window opens for a moment too, and is not this one.
  const find = () => inside.contexts()[0]?.pages().find((page) => page.url() === "http://tauri.localhost/");
  let page = find();
  for (const limit = Date.now() + 10_000; !page && Date.now() < limit; page = find()) {
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  assert.ok(page, "the main window did not open");
  // A step that gets stuck fails by its own name, and not in a later one.
  page.setDefaultTimeout(10_000);
  page.on("pageerror", (error) => assert.fail(error));
  page.on("console", (message) => {
    if (message.type() === "error") console.error(`app: ${message.text()}`);
  });
  await page.getByLabel("Seu nome").waitFor();
  return page;
}

const watch = async (name: string) =>
  watchAs(name, await app.getByLabel("Link da sala").inputValue());

async function watchAs(name: string, link: string): Promise<Page> {
  const viewport = { width: 1280, height: 820 };
  const context = await chrome.newContext({ locale: "pt-BR", viewport, ignoreHTTPSErrors: true });
  await context.addInitScript(() => {
    const connections: RTCPeerConnection[] = [];
    window.RTCPeerConnection = class extends RTCPeerConnection {
      constructor(configuration?: RTCConfiguration) {
        super(configuration);
        connections.push(this);
      }
    };
    Object.assign(window, { connections });
  });
  const page = await context.newPage();
  await page.goto(link);
  await page.getByLabel("Seu nome").fill(name);
  await page.getByRole("button", { name: "Entrar na sala" }).click();
  return page;
}

/** Frames in a second at each step, to know where they were lost. */
async function framesPerSecond(page: Page) {
  const count = () =>
    page.evaluate(async () => {
      const now = { received: 0, decoded: 0, painted: 0 };
      for (const connection of (window as unknown as { connections: RTCPeerConnection[] }).connections) {
        for (const report of (await connection.getStats()).values()) {
          if (report.type !== "inbound-rtp" || report.kind !== "video") continue;
          now.received += report.framesReceived ?? 0;
          now.decoded += report.framesDecoded ?? 0;
        }
      }
      now.painted = document.querySelector("video")?.getVideoPlaybackQuality().totalVideoFrames ?? 0;
      return now;
    });
  const before = await count();
  await page.waitForTimeout(1000);
  const after = await count();
  return {
    received: after.received - before.received,
    decoded: after.decoded - before.decoded,
    painted: after.painted - before.painted,
  };
}

async function keepsMoving(page: Page) {
  await page.waitForFunction(() => (document.querySelector("video")?.videoWidth ?? 0) > 0);
  const seconds = [];
  // The PC may be busy with something else for a moment.
  for (let attempt = 0; attempt < 5; attempt += 1) {
    const frames = await framesPerSecond(page);
    // This PC may be too busy to also watch at the full pace.
    if (frames.received > 50 && frames.painted > 0) return;
    seconds.push(frames);
  }
  assert.fail(`too few frames: ${JSON.stringify(seconds)}`);
}

/** Loudest that one frequency gets in what the page hears, in a bit over a second. */
async function level(page: Page, frequency: number): Promise<number> {
  return page.locator("audio").evaluate(async (audio: HTMLAudioElement, frequency) => {
    const context = new AudioContext();
    const analyser = context.createAnalyser();
    analyser.fftSize = 16_384;
    context.createMediaStreamSource(audio.srcObject as MediaStream).connect(analyser);
    analyser.smoothingTimeConstant = 0;
    const bins = new Float32Array(analyser.frequencyBinCount);
    const at = Math.round((frequency * analyser.fftSize) / context.sampleRate);
    let loudest = -200;
    for (const end = performance.now() + 1500; performance.now() < end; ) {
      await new Promise((resolve) => setTimeout(resolve, 100));
      analyser.getFloatFrequencyData(bins);
      loudest = Math.max(loudest, ...bins.slice(at - 2, at + 3));
    }
    await context.close();
    return loudest;
  }, frequency);
}

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

/** Goes to whoever has it registered, no matter which window is in front. */
function pressShortcut() {
  const keys = "Add-Type -AssemblyName System.Windows.Forms; [Windows.Forms.SendKeys]::SendWait('^+p')";
  execFileSync("powershell", ["-NoProfile", "-Command", keys]);
}

async function start(sound: "Tudo" | "Sem som", confirm = "Começar") {
  assert.equal(await button(app, confirm).isDisabled(), true);
  await button(app, sound).click();
  await button(app, confirm).click();
  await app.getByText("Você está transmitindo").waitFor();
}

/** Quiet and short, because it comes out of the speakers of whoever is at this PC. */
async function withTone<T>(run: () => Promise<T>): Promise<T> {
  tone = spawn(path("target/release/audio-probe.exe"), ["tom", "--hz", "660", "--volume", "0.003", "--vida-ms", "60000"]);
  await app.waitForTimeout(700);
  try {
    return await run();
  } finally {
    tone.kill();
  }
}

test("creates a room and transmits the screen with sound", async () => {
  await app.screenshot({ path: `${shots}app-home.png` });
  await button(app, "Criar sala").click();
  await app.getByText("Coloque seu nome").waitFor();
  await app.getByLabel("Seu nome").fill("Duda");
  // Usually less than the time to write a name.
  await app.waitForTimeout(3500);
  await button(app, "Criar sala").click();
  await app.getByText("Só tem você aqui").waitFor();
  await app.screenshot({ path: `${shots}app-empty.png` });
  await button(app, "Convidar").click();
  await app.screenshot({ path: `${shots}app-invite.png` });
  friend = await watch("Ana");
  await button(app, "Fechar").last().click();
  await app.getByText("Na sala (2)").waitFor();

  await button(app, "Transmitir").click();
  const standard = button(app, "1080p a 30 fps até 4 Mbps");
  assert.equal(await standard.getAttribute("aria-pressed"), "true");
  await button(app, "1080p a 60 fps até 6 Mbps").click();
  await start("Tudo");
  await keepsMoving(friend);
  await friend.getByText("Tela 1, 1080p a 60 fps").waitFor();
  const heard = await withTone(() => level(friend, 660));
  assert.ok(heard > -90, `660 Hz at ${heard} dB`);
  await app.screenshot({ path: `${shots}app-live.png` });
  await friend.screenshot({ path: `${shots}app-friend.png` });
});

test("lets through only the programs that were chosen", async () => {
  const change = async (choose: () => Promise<void>) => {
    await button(app, "Trocar").click();
    await choose();
    await button(app, "Trocar agora").click();
    await app.getByRole("dialog").waitFor({ state: "detached" });
    // The sound of the last source may still be on its way.
    await friend.waitForTimeout(1500);
    return level(friend, 660);
  };
  const TONE = /audio-probe/i;
  await withTone(async () => {
    const alone = await change(async () => {
      await button(app, "Um programa").click();
      await app.getByRole("radio", { name: TONE }).click();
    });
    assert.ok(alone > -90, `the chosen program did not go: ${alone} dB`);
    await app.getByText(/som de audio-probe/i).waitFor();

    const without = await change(async () => {
      await button(app, "Tudo").click();
      const program = app.getByRole("switch", { name: TONE });
      assert.equal(await program.getAttribute("aria-checked"), "true");
      await program.click();
      assert.equal(await program.getAttribute("aria-checked"), "false");
    });
    assert.ok(without < alone - 20, `${without} dB with it off, ${alone} dB alone`);

    const all = await change(() => button(app, "Tudo").click());
    assert.ok(all > alone - 6, `${all} dB with everything, ${alone} dB alone`);
  });
});

test("shows the own screen only when asked, enlarged or set aside", async () => {
  const own = app.getByRole("region", { name: "Sua tela" });
  assert.equal(await own.count(), 0);
  await button(app, "Ver sua tela").click();
  await app.waitForTimeout(500);
  const width = async () => (await own.boundingBox())?.width ?? 0;
  const before = await width();
  assert.ok(before > 700, `only ${before} px`);
  const painted = await own.locator("canvas").evaluate((canvas: HTMLCanvasElement) => {
    const { data } = canvas.getContext("2d")!.getImageData(canvas.width / 2 - 50, 100, 100, 400);
    return data.some((value, at) => at % 4 !== 3 && value > 0);
  });
  assert.ok(painted || !(await app.evaluate(() => document.hasFocus())));
  await button(app, "Aumentar sua tela").click();
  assert.ok((await width()) > before, `${await width()} px, not more than ${before}`);
  await app.waitForTimeout(500);
  await app.screenshot({ path: `${shots}app-own-enlarged.png` });
  await button(app, "Diminuir sua tela").click();
  await button(app, "Esconder sua tela").click();
  assert.equal(await own.count(), 0);
  await app.waitForTimeout(500);
  await app.screenshot({ path: `${shots}app-own-aside.png` });
  await button(app, "Ver sua tela").click();
  assert.equal(await width(), before);
});

test("pauses by the button and by the shortcut, and goes on while minimized", async () => {
  await button(app, "Pausar").click();
  await app.getByText("Transmissão pausada").waitFor();
  await friend.getByText("Duda pausou a transmissão.").waitFor();
  await app.screenshot({ path: `${shots}app-paused.png` });
  await friend.screenshot({ path: `${shots}app-friend-paused.png` });
  pressShortcut();
  await app.getByText("Você está transmitindo").waitFor();
  await keepsMoving(friend);

  // Behind the game it keeps the same pace.
  await button(app, "Minimizar").click();
  await app.waitForTimeout(300);
  await keepsMoving(friend);
});

/** A window of our own, which draws like a game. It belongs to a program without sound. */
async function openWindow() {
  const size = ["--largura", "1280", "--altura", "720"];
  game = spawn(path("target/release/video-probe.exe"), ["palco", ...size]);
  await new Promise<void>((resolve, reject) => {
    game?.stdout?.once("data", () => resolve());
    game?.once("exit", () => reject(new Error("the test window did not open")));
  });
}

/** Picks what `name` says, with the sound that it comes with or another one. */
async function change(name: string, sound?: string) {
  await button(app, "Trocar").click();
  await button(app, name).click();
  if (sound) await button(app, sound).click();
  else assert.equal(await button(app, "Só a janela").getAttribute("aria-pressed"), "true");
  await button(app, "Trocar agora").click();
  await app.getByRole("dialog").waitFor({ state: "detached" });
}

interface Watched {
  /** Longest time without a new image, in ms. */
  longest: number;
  /** Time with nothing in the picture, in ms. */
  blank: number;
  stop(): void;
}

/** What the friend sees while `run` happens. */
async function watchClosely(page: Page, run: () => Promise<void>) {
  const watched = await page.evaluateHandle(() => {
    const video = document.querySelector("video")!;
    const seen: Watched = { longest: 0, blank: 0, stop: () => (stopped = true) };
    let stopped = false;
    let [image, look] = [performance.now(), performance.now()];
    const onImage = () => {
      const now = performance.now();
      seen.longest = Math.max(seen.longest, now - image);
      image = now;
      if (!stopped) video.requestVideoFrameCallback(onImage);
    };
    const onLook = () => {
      const now = performance.now();
      if (!video.isConnected || video.readyState < 2) seen.blank += now - look;
      look = now;
      if (!stopped) requestAnimationFrame(onLook);
    };
    video.requestVideoFrameCallback(onImage);
    requestAnimationFrame(onLook);
    return seen;
  });
  await run();
  return watched.evaluate((seen) => {
    seen.stop();
    return { longest: Math.round(seen.longest), blank: Math.round(seen.blank) };
  });
}

test("changes picture and sound five times without the friend noticing", async () => {
  await openWindow();
  await withTone(async () => {
    const turns: [string, string | undefined, string, boolean][] = [
      ["video-probe", undefined, "video-probe", false],
      ["Tela 1", "Tudo", "Tela 1", true],
      ["video-probe", "Tudo", "video-probe", true],
      ["Tela 1", "Sem som", "Tela 1", false],
      ["video-probe", undefined, "video-probe", false],
    ];
    const all = [];
    for (const [name, sound, shown, isHeard] of turns) {
      const seen = await watchClosely(friend, async () => {
        await change(name, sound);
        await friend.getByText(`${shown}, 1080p a 60 fps`).waitFor();
        // Until after the old source is gone.
        await friend.waitForTimeout(1800);
      });
      const heard = sound === "Sem som" ? -200 : await level(friend, 660);
      all.push({ name, ...seen, heard: Math.round(heard) });
      assert.equal(heard > -90, isHeard, JSON.stringify(all));
    }
    // Before the two sources overlapped, it was about 330 and 120. One image at 60 fps takes 17.
    for (const { longest, blank } of all) assert.ok(longest < 200 && blank < 50, JSON.stringify(all));
  });
  await app.getByText("video-probe, 1080p a 60 fps, som de video-probe").waitFor();

  await button(app, "Trocar").click();
  const pressed = app.locator("button[aria-pressed=true]");
  await pressed.filter({ hasText: "video-probe" }).waitFor();
  await pressed.filter({ hasText: "Só a janela" }).waitFor();
  await app.bringToFront();
  // The big picture and the small one.
  for (const canvas of [app.locator(".picker-preview canvas"), pressed.locator("canvas")]) {
    const isRed = () =>
      canvas.evaluate((canvas: HTMLCanvasElement) => {
        const [red = 0, green = 0, blue = 0] = canvas.getContext("2d")!.getImageData(12, 7, 1, 1).data;
        return !document.hasFocus() || (red > 150 && green < 60 && blue < 60);
      });
    for (const limit = Date.now() + 8000; !(await isRed()); await app.waitForTimeout(200)) {
      assert.ok(Date.now() < limit, "the picture of the window did not show up");
    }
  }

  // Out of sight, it is still there to be chosen, and opens again.
  game?.stdin?.write("minimizar\n");
  await app.getByText("Está minimizada. Vai abrir quando você começar.").waitFor();
  await button(app, "Trocar agora").click();
  await app.getByRole("dialog").waitFor({ state: "detached" });
  await app.getByText("Você está transmitindo").waitFor();
  await friend.getByText("Duda minimizou ou fechou a janela.").waitFor({ state: "detached" });
  await keepsMoving(friend);
});

test("shows a single window, and says when it is minimized or closed", async () => {
  const tell = (command: string) => game?.stdin?.write(`${command}\n`);
  const corners = () =>
    friend.locator("video").evaluate((video: HTMLVideoElement) => {
      const canvas = new OffscreenCanvas(100, 100);
      const context = canvas.getContext("2d")!;
      context.drawImage(video, 0, 0, 100, 100);
      const points = [[5, 5], [95, 5], [5, 95], [95, 95]] as const;
      return points.map(([x, y]) => [...context.getImageData(x, y, 1, 1).data.slice(0, 3)]);
    });
  const isTheWindow = async () => {
    const expected = [[204, 0, 0], [0, 204, 0], [0, 0, 204], [128, 128, 128]];
    const seen = await corners();
    return seen.flat().every((value, at) => Math.abs(value - expected.flat()[at]!) < 20);
  };
  for (const limit = Date.now() + 10_000; !(await isTheWindow()); ) {
    assert.ok(Date.now() < limit, `the friend sees ${JSON.stringify(await corners())}`);
    await friend.waitForTimeout(200);
  }
  await keepsMoving(friend);
  const notice = friend.getByText("Duda minimizou ou fechou a janela.");
  assert.equal(await notice.count(), 0);

  const ownNotice = app.getByText("Você minimizou ou fechou a janela");
  tell("minimizar");
  await notice.waitFor();
  await ownNotice.waitFor();
  assert.ok(await isTheWindow());
  await friend.screenshot({ path: `${shots}app-friend-away.png` });
  tell("restaurar");
  await notice.waitFor({ state: "detached" });
  await ownNotice.waitFor({ state: "detached" });
  await keepsMoving(friend);

  tell("fechar");
  await notice.waitFor();
  await friend.waitForTimeout(4000);
  assert.ok(await isTheWindow());
  // Someone who comes now sees the same.
  const late = await watchAs("Bia", friend.url());
  await late.getByText("Duda minimizou ou fechou a janela.").waitFor();
  await late.waitForFunction(() => (document.querySelector("video")?.videoWidth ?? 0) > 0);
  await button(late, "Sair").click();
  await ownNotice.waitFor();
});

test("changes the source without leaving the air, and keeps going when someone leaves", async () => {
  const other = await watchAs("Bia", friend.url());
  await keepsMoving(other);
  await button(other, "Sair").click();
  await app.waitForTimeout(1000);
  await keepsMoving(friend);

  await button(app, "Trocar").click();
  await button(app, "720p a 60 fps até 3 Mbps").click();
  await start("Sem som", "Trocar agora").catch(() => {});
  await friend.getByText("Tela 1, 720p a 60 fps").waitFor();
  await friend.getByText("Sem som").waitFor();
  await friend.getByText("Duda minimizou ou fechou a janela.").waitFor({ state: "detached" });
  await keepsMoving(friend);
  await button(app, "Parar").click();
  await app.getByText("Você parou de transmitir").waitFor();
  await friend.getByText("Ninguém está transmitindo").waitFor();
  await button(app, "Sair").click();
  await button(app, "Criar sala").waitFor();
});

test("the friend's sound that comes out of the app does not go back to the room", async () => {
  const VOLUME = 5;
  const args = ["sala", "--padrao", "--nome", "Ana", "--segundos", "60", "--api", API_URL, "--web", WEB_URL];
  transmitter = spawn(path("target/release/video-probe.exe"), args);
  const link = await new Promise<string>((resolve, reject) => {
    let output = "";
    transmitter?.stdout?.on("data", (chunk: Buffer) => {
      output += chunk;
      const found = /Assista em (\S+)/.exec(output)?.[1];
      if (found) resolve(found);
    });
    transmitter?.on("exit", () => reject(new Error(output)));
  });
  await app.getByLabel("Seu nome").fill("Duda");
  await app.getByLabel("Tem um link?").fill(link);
  await button(app, "Entrar").click();
  await app.getByRole("region", { name: "Tela de Ana" }).waitFor();
  await app.getByLabel("Volume de Ana").fill(String(VOLUME));
  await button(app, "Transmitir").click();
  await start("Tudo");
  await app.waitForTimeout(1200);
  await app.screenshot({ path: `${shots}app-watching.png` });
  const other = await watchAs("Bia", link);
  // She starts by watching whoever shows up first.
  await other.getByRole("region", { name: "Tela de" }).waitFor();
  if (await button(other, "Assistir Duda").count()) {
    await button(other, "Parar de assistir Ana").click();
    await button(other, "Assistir Duda").click();
  }
  await other.getByRole("region", { name: "Tela de Duda" }).waitFor();
  await keepsMoving(other);
  const mine = await withTone(() => level(other, 660));
  assert.ok(mine > -90, `the PC's sound did not go: ${mine} dB`);
  // Ana beeps in every window, so an echo would be in all of them, as loud as the app plays her.
  // Whatever else plays on this PC also has some of that frequency, but not all the time.
  const windows = [];
  for (let attempt = 0; attempt < 8; attempt += 1) {
    const [back, inApp] = await Promise.all([level(other, 440), level(app, 440)]);
    assert.ok(inApp > -70, `the app does not play Ana: ${inApp} dB`);
    const echo = inApp + 20 * Math.log10(VOLUME / 100);
    if (back < echo - 8) return;
    windows.push({ back, echo });
  }
  assert.fail(`Ana comes back: ${JSON.stringify(windows)}`);
});

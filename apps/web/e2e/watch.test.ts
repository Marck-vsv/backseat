// Real screen-like video and sound, from the Rust transmitter to a real Chrome.
// Needs Windows, the test database, `npm run build` and the release build of video-probe.
// Set E2E_GPU to encode on a card that the browser is not using, such as NVIDIA.
import assert from "node:assert/strict";
import { type ChildProcess, spawn } from "node:child_process";
import { mkdirSync } from "node:fs";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import { type Browser, type BrowserContextOptions, chromium, type Page } from "playwright";

import { API_URL, startServices, WEB_URL } from "../../../scripts/dev.mjs";

const root = new URL("../../../", import.meta.url);
const probe = fileURLToPath(new URL("target/release/video-probe.exe", root));
const shots = fileURLToPath(new URL("target/e2e/", root));
const PATTERN = [[204, 0, 0], [0, 204, 0], [0, 0, 204], [128, 128, 128]];

let stop: () => void;
let browser: Browser;
let transmitter: ChildProcess;
let other: ChildProcess | undefined;
let link: string;
let output = "";

before(async () => {
  mkdirSync(shots, { recursive: true });
  stop = await startServices("preview");
  const args = ["sala", "--padrao", "--nome", "Ana", "--segundos", "130"];
  args.push("--api", API_URL, "--web", WEB_URL);
  if (process.env.E2E_GPU) args.push("--placa", process.env.E2E_GPU);
  transmitter = spawn(probe, args);
  link = await new Promise<string>((resolve, reject) => {
    const read = (chunk: Buffer) => {
      output += chunk;
      const found = /Assista em (\S+)/.exec(output)?.[1];
      if (found) resolve(found);
    };
    transmitter.stdout?.on("data", read);
    transmitter.stderr?.on("data", read);
    transmitter.on("exit", () => reject(new Error(output)));
  });
  browser = await chromium.launch({ channel: "chrome" });
});

after(async () => {
  await browser?.close();
  transmitter?.kill();
  other?.kill();
  stop?.();
});

async function open(address: string, options: BrowserContextOptions = {}): Promise<Page> {
  const viewport = { width: 1280, height: 820 };
  const context = await browser.newContext({ locale: "pt-BR", viewport, ignoreHTTPSErrors: true, ...options });
  const page = await context.newPage();
  page.on("pageerror", (error) => assert.fail(error));
  await page.goto(address);
  return page;
}

async function enter(name: string, options?: BrowserContextOptions): Promise<Page> {
  const page = await open(link, options);
  await page.getByLabel("Seu nome").fill(name);
  await page.getByRole("button", { name: "Entrar na sala" }).click();
  return page;
}

const people = (page: Page) => page.locator(".person-name").allTextContents();

async function frames(page: Page): Promise<number> {
  return page.locator("video").evaluate((video: HTMLVideoElement) => video.getVideoPlaybackQuality().totalVideoFrames);
}

async function seesThePattern(page: Page) {
  await page.waitForFunction(() => (document.querySelector("video")?.videoWidth ?? 0) > 0);
  const [first] = [await frames(page)];
  await page.waitForTimeout(1000);
  const seen = (await frames(page)) - first;
  assert.ok(seen > 40, `only ${seen} frames in a second`);
  const colors = await page.locator("video").evaluate((video: HTMLVideoElement) => {
    const context = new OffscreenCanvas(4, 4).getContext("2d");
    context?.drawImage(video, 0, 0, 4, 4);
    return [[0, 0], [3, 0], [0, 3], [3, 3]].map(([x = 0, y = 0]) =>
      Array.from(context?.getImageData(x, y, 1, 1).data.slice(0, 3) ?? []),
    );
  });
  const close = colors.flat().every((value, at) => Math.abs(value - (PATTERN.flat()[at] ?? 0)) <= 12);
  assert.ok(close, JSON.stringify(colors));
}

/** Loudest sample in a bit over a second, which always has a beep. */
async function loudness(page: Page): Promise<number> {
  return page.locator("audio").evaluate(async (audio: HTMLAudioElement) => {
    const context = new AudioContext();
    const analyser = context.createAnalyser();
    context.createMediaStreamSource(audio.srcObject as MediaStream).connect(analyser);
    const samples = new Float32Array(analyser.fftSize);
    let loudest = 0;
    for (const end = performance.now() + 1300; performance.now() < end; ) {
      analyser.getFloatTimeDomainData(samples);
      loudest = Math.max(loudest, ...samples.map(Math.abs));
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    await context.close();
    return loudest;
  });
}

test("watches by the link, with picture and sound", async () => {
  const page = await enter("Bia");
  await seesThePattern(page);
  assert.deepEqual(await people(page), ["Bia (você)", "Ana"]);
  await page.getByText("Tela 1, 1080p a 60 fps").waitFor();
  const heard = await loudness(page);
  assert.ok(heard > 0.03, `loudness ${heard}`);
  await page.screenshot({ path: `${shots}room.png` });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({ path: `${shots}room-phone.png` });
  await page.setViewportSize({ width: 1280, height: 820 });

  const volume = page.getByLabel("Volume de Ana");
  const level = () => page.locator("audio").evaluate((audio: HTMLAudioElement) => audio.volume);
  assert.equal(await level(), 1);
  await volume.fill("30");
  assert.equal(await level(), 0.3);
  await page.getByRole("button", { name: "Tirar o som de Ana" }).click();
  assert.equal(await level(), 0);
  await page.getByRole("button", { name: "Ligar o som de Ana" }).click();
  assert.equal(await level(), 0.3);

  // It comes back by itself, only once.
  await page.reload();
  await seesThePattern(page);
  assert.deepEqual(await people(page), ["Bia (você)", "Ana"]);
  assert.equal(await level(), 0.3);

  // Whoever leaves stays out.
  await page.getByRole("button", { name: "Sair" }).click();
  await page.getByText("Você saiu da sala").waitFor();
  await page.reload();
  assert.equal(await page.getByLabel("Seu nome").inputValue(), "Bia");
  await page.context().close();
});

test("the controls of a screen only cover it when they are needed", async () => {
  const page = await enter("Bia");
  await seesThePattern(page);
  const shows = (opacity: string) =>
    page.waitForFunction((opacity) => {
      const bar = document.querySelector(".tile-bar");
      return !!bar && getComputedStyle(bar).opacity === opacity;
    }, opacity);
  await page.mouse.move(1, 1);
  await shows("0");
  await page.screenshot({ path: `${shots}room-clear.png` });
  await page.locator(".tile").hover();
  await shows("1");
  await page.screenshot({ path: `${shots}room-hover.png` });
  // A click must not leave them there after the mouse goes away.
  await page.getByRole("button", { name: "Tirar o som de Ana" }).click();
  await page.mouse.move(1, 1);
  await shows("0");
  await page.keyboard.press("Tab");
  await shows("1");
  await page.context().close();
});

test("the picture survives a key change when someone leaves", async () => {
  const [stays, leaves] = await Promise.all([enter("Bia"), enter("Caio")]);
  await Promise.all([seesThePattern(stays), seesThePattern(leaves)]);
  const changes = () => output.match(/a chave mudou/g)?.length ?? 0;
  const before = changes();
  await leaves.getByRole("button", { name: "Sair" }).click();
  await leaves.getByText("Você saiu da sala").waitFor();
  while (changes() === before) await stays.waitForTimeout(50);
  await stays.waitForTimeout(500);
  await seesThePattern(stays);
  assert.ok((await loudness(stays)) > 0.03);
  await stays.context().close();
});

test("stopping ends the reception, and watching again brings it back", async () => {
  const page = await enter("Bia");
  await seesThePattern(page);
  await page.getByRole("button", { name: "Parar de assistir" }).click();
  await page.getByRole("button", { name: "Assistir Ana", exact: true }).waitFor();
  assert.equal(await page.locator("video, audio").count(), 0);
  await page.getByRole("button", { name: "Assistir Ana", exact: true }).click();
  await seesThePattern(page);
  await page.context().close();
});

test("takes the whole screen on a phone, and only there", async () => {
  const phone = { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true };
  const isFull = (page: Page) => page.evaluate(() => document.fullscreenElement?.className === "room");
  const onPhone = await enter("Bia", phone);
  await seesThePattern(onPhone);
  // There is no mouse to call the controls back.
  assert.equal(await onPhone.locator(".tile-bar").evaluate((bar) => getComputedStyle(bar).opacity), "1");
  await onPhone.getByRole("button", { name: "Aumentar a tela de Ana" }).tap();
  const reduce = { name: "Diminuir a tela de Ana" };
  await onPhone.getByRole("button", reduce).waitFor();
  assert.ok(await isFull(onPhone));
  await onPhone.screenshot({ path: `${shots}full-phone.png` });
  await seesThePattern(onPhone);
  await onPhone.getByRole("button", reduce).tap();
  await onPhone.getByRole("button", { name: "Aumentar a tela de Ana" }).waitFor();
  assert.ok(!(await isFull(onPhone)));
  await onPhone.context().close();

  const onDesktop = await enter("Bia");
  await onDesktop.getByRole("button", { name: "Aumentar a tela de Ana" }).click();
  await onDesktop.getByRole("button", reduce).waitFor();
  assert.ok(!(await isFull(onDesktop)));
  assert.equal(await onDesktop.locator("aside").count(), 0);
  await onDesktop.context().close();
});

test("takes a pasted link, and offers the app", async () => {
  const page = await open(`${WEB_URL}/join`);
  await page.getByLabel("Seu nome").fill("Bia");
  await page.getByRole("button", { name: "Entrar na sala" }).click();
  await page.getByText("Cole o link da sala.").waitFor();
  await page.getByLabel("Tem um link?").fill(link);
  await page.getByRole("button", { name: "Entrar na sala" }).click();
  await seesThePattern(page);
  assert.equal(page.url(), link);
  await page.getByRole("button", { name: "Sair" }).click();
  await page.getByRole("button", { name: "Entrar de novo" }).click();
  const app = page.getByRole("link", { name: "Abrir no app" });
  assert.equal(await app.getAttribute("href"), `backseat://${new URL(link).pathname.replace("/join/", "")}`);
  await page.screenshot({ path: `${shots}join.png` });
  await page.context().close();
});

test("still opens the links that the first app made", async () => {
  const page = await open(link.replace("/join/", "/"));
  await page.getByLabel("Seu nome").fill("Bia");
  await page.getByRole("button", { name: "Entrar na sala" }).click();
  await seesThePattern(page);
  assert.equal(page.url(), link);
  await page.context().close();
});

test("tells that the room has closed, in both languages", async () => {
  for (const [locale, name, submit, title] of [
    ["pt-BR", "Seu nome", "Entrar na sala", "Essa sala já fechou"],
    ["en-US", "Your name", "Join room", "This room is closed"],
  ] as const) {
    const page = await open(`${WEB_URL}/join/0000-0000`, { locale });
    await page.getByRole("button", { name: submit }).click();
    await page.getByRole("alert").waitFor();
    await page.getByLabel(name).fill("Bia");
    await page.screenshot({ path: `${shots}join-${locale}.png` });
    await page.getByRole("button", { name: submit }).click();
    await page.getByRole("heading", { name: title }).waitFor();
    await page.context().close();
  }
});

test("fills the window or the screen, with the other streams in a menu", async () => {
  const args = ["sala", "--padrao", "--nome", "Caio", "--segundos", "90", "--api", API_URL];
  other = spawn(probe, [...args, "--codigo", new URL(link).pathname.replace("/join/", "")], { stdio: "ignore" });
  const page = await enter("Bia");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const tile = (name: string) => page.getByRole("region", { name: `Tela de ${name}` });
  const isFull = () => page.evaluate(() => document.fullscreenElement?.className === "room");
  const fills = async (name: string) => {
    const box = await tile(name).boundingBox();
    const size = await page.evaluate(() => [innerWidth, innerHeight, document.documentElement.scrollHeight]);
    assert.deepEqual([box?.width, box?.height, box?.height], size);
  };
  await button("Assistir Caio").waitFor();
  await button("Aumentar a tela de Ana").click();
  for (const [width, height] of [[1920, 940], [700, 900], [1280, 720]] as const) {
    await page.setViewportSize({ width, height });
    await fills("Ana");
  }

  await button("Outras transmissões").click();
  await page.screenshot({ path: `${shots}enlarged-menu.png` });
  await button("Assistir Caio").click();
  await fills("Caio");
  await button("Outras transmissões").click();
  // It was being watched, so it shows there too.
  await page.waitForFunction(() => (document.querySelector<HTMLVideoElement>(".stream-menu video")?.videoWidth ?? 0) > 0);
  await page.waitForFunction(() => (document.querySelector<HTMLVideoElement>(".tile video")?.videoWidth ?? 0) > 0);
  await page.screenshot({ path: `${shots}enlarged-menu-live.png` });
  await page.keyboard.press("Escape");
  assert.equal(await page.locator(".stream-menu").count(), 0);
  await fills("Caio");

  const opacity = () => page.locator(".tile-bar").evaluate((bar) => getComputedStyle(bar).opacity);
  await page.mouse.move(400, 200);
  await page.waitForTimeout(400);
  assert.equal(await opacity(), "1");
  await page.waitForTimeout(3000);
  assert.equal(await opacity(), "0");
  await page.screenshot({ path: `${shots}enlarged-idle.png` });
  await page.mouse.move(420, 220);

  await button("Tela cheia").click();
  await button("Sair da tela cheia").waitFor();
  assert.ok(await isFull());
  await button("Outras transmissões").click();
  await button("Assistir Ana").click();
  await tile("Ana").waitFor();
  assert.ok(await isFull());
  await button("Sair da tela cheia").click();
  await button("Tela cheia").waitFor();
  await fills("Ana");

  await page.keyboard.press("Escape");
  await page.locator("aside").waitFor();
  assert.equal(await page.locator(".tile").count(), 2);
  await page.mouse.move(400, 200);
  await page.screenshot({ path: `${shots}two-streams.png` });

  const box = async (name: string) => (await tile(name).boundingBox())!;
  const level = (at: number) => page.locator("audio").nth(at).evaluate((audio: HTMLAudioElement) => audio.volume);
  const levels = async () => [await level(0), await level(1)];
  const scrolls = () => page.evaluate(() => document.documentElement.scrollHeight > innerHeight);
  assert.deepEqual(await levels(), [1, 1]);
  const before = await box("Ana");
  await button("Focar em Caio").click();
  await page.screenshot({ path: `${shots}focus.png` });
  const [large, small] = [await box("Caio"), await box("Ana")];
  assert.ok(large.width > before.width && large.width > 2.5 * small.width, `${large.width} and ${small.width} px`);
  assert.ok(small.y >= large.y + large.height);
  assert.ok(!(await scrolls()));
  assert.deepEqual(await levels(), [0, 1]);
  await tile("Ana").hover();
  await button("Ligar o som de Ana").click();
  assert.deepEqual(await levels(), [1, 1]);
  // It is still on in the whole window.
  await button("Aumentar a tela de Caio").click();
  assert.deepEqual(await levels(), [1, 1]);
  await button("Outras transmissões").click();
  await button("Tirar o som de Ana").click();
  assert.deepEqual(await levels(), [0, 1]);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await button("Focar em Ana").click();
  assert.deepEqual(await levels(), [1, 0]);
  await button("Tirar o foco de Ana").click();
  assert.deepEqual(await levels(), [1, 1]);
  assert.deepEqual(await box("Ana"), before);

  const person = (name: string) => page.locator("aside li button", { hasText: name });
  await person("Caio").click();
  await button("Assistir Caio").waitFor();
  assert.equal(await page.locator(".tile").count(), 1);
  await page.screenshot({ path: `${shots}one-and-card.png` });
  await person("Caio").click();
  await tile("Caio").waitFor();
  assert.equal(await person("Caio").getAttribute("aria-pressed"), "true");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: `${shots}two-streams-phone.png`, fullPage: true });
  await page.setViewportSize({ width: 1280, height: 720 });
  await tile("Caio").getByRole("button", { name: "Tela cheia" }).click();
  await button("Sair da tela cheia").waitFor();
  await page.keyboard.press("Escape");
  await page.locator("aside").waitFor();
  assert.ok(!(await isFull()));
  await page.context().close();
});

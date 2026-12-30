// Real screen-like video and sound, from the Rust transmitter to a real Chrome.
// Needs Windows, the test database, `npm run build` and the release build of video-probe.
import assert from "node:assert/strict";
import { type ChildProcess, spawn } from "node:child_process";
import { mkdirSync } from "node:fs";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import { type Browser, chromium, type Page } from "playwright";

import { API_URL, startServices, WEB_URL } from "../../../scripts/dev.mjs";

const root = new URL("../../../", import.meta.url);
const probe = fileURLToPath(new URL("target/release/video-probe.exe", root));
const shots = fileURLToPath(new URL("target/e2e/", root));
const PATTERN = [[204, 0, 0], [0, 204, 0], [0, 0, 204], [128, 128, 128]];

let stop: () => void;
let browser: Browser;
let transmitter: ChildProcess;
let link: string;
let output = "";

before(async () => {
  mkdirSync(shots, { recursive: true });
  stop = await startServices("preview");
  transmitter = spawn(probe, ["sala", "--padrao", "--nome", "Ana", "--segundos", "80", "--api", API_URL]);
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
  stop?.();
});

async function enter(name: string, address = link): Promise<Page> {
  const context = await browser.newContext({ locale: "pt-BR", viewport: { width: 1280, height: 760 } });
  const page = await context.newPage();
  page.on("pageerror", (error) => assert.fail(error));
  await page.goto(address);
  await page.getByLabel("Seu nome").fill(name);
  await page.getByRole("button", { name: "Entrar na sala" }).click();
  return page;
}

const people = (page: Page) => page.locator("aside li > span").allTextContents();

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
  assert.deepEqual(await people(page), ["Ana", "Bia"]);
  const heard = await loudness(page);
  assert.ok(heard > 0.03, `loudness ${heard}`);
  await page.screenshot({ path: `${shots}room.png` });
  await page.setViewportSize({ width: 390, height: 800 });
  await page.screenshot({ path: `${shots}room-phone.png` });
  await page.setViewportSize({ width: 1280, height: 760 });

  const volume = page.getByLabel("Volume de Ana");
  const level = () => page.locator("audio").evaluate((audio: HTMLAudioElement) => audio.volume);
  assert.equal(await level(), 1);
  await volume.fill("30");
  assert.equal(await level(), 0.3);
  await page.getByRole("button", { name: "Silenciar" }).click();
  assert.equal(await level(), 0);
  await page.getByRole("button", { name: "Reativar o som" }).click();
  assert.equal(await level(), 0.3);

  await page.reload();
  assert.equal(await page.getByLabel("Seu nome").inputValue(), "Bia");
  await page.getByRole("button", { name: "Entrar na sala" }).click();
  await seesThePattern(page);
  assert.deepEqual(await people(page), ["Ana", "Bia"]);
  assert.equal(await level(), 0.3);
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
  await page.getByText("Você parou de assistir").waitFor();
  assert.equal(await page.locator("video, audio").count(), 0);
  await page.getByRole("button", { name: "Assistir Ana" }).click();
  await seesThePattern(page);
  await page.context().close();
});

test("explains a wrong code, in both languages", async () => {
  const page = await enter("Bia", `${WEB_URL}/0000-0000`);
  await page.getByText("Não há sala aberta com este código").waitFor();
  await page.getByLabel("Idioma").selectOption("en");
  await page.getByText("There is no open room with this code").waitFor();
  await page.getByText("What the encryption protects").click();
  await page.screenshot({ path: `${shots}join.png` });
  await page.setViewportSize({ width: 360, height: 740 });
  await page.screenshot({ path: `${shots}join-phone.png` });
  await page.context().close();
});

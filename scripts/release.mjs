// Builds, signs and publishes a version of the Windows app. Nothing leaves this PC before the
// person says so. Usage: npm run release [VERSION]. Without one, it is the next patch.
// `npm run release:fast [VERSION] ["WHAT CHANGED"]` asks nothing, and ends like a release made
// by GitHub: the server updated and the version on hold.
import { spawn } from "node:child_process";
import { createHash, createPublicKey, verify } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { Writable } from "node:stream";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const REPOSITORY = "Marck-vsv/backseat";
const KEY = process.env.TAURI_SIGNING_PRIVATE_KEY ?? join(homedir(), ".tauri", "backseat.key");
export const VERSION_FILES = ["apps/desktop/package.json", "package-lock.json"];
const SERVER = ["compose", "-f", "infra/compose.yml"];
const RELEASES = [...SERVER, "exec", "-T", "api", "backseat-api", "release"];
const SERVER_DOCKER = { DOCKER_CONTEXT: process.env.DOCKER_CONTEXT ?? "backseat" };

export class Stop extends Error {}

const read = (path) => readFileSync(join(root, path), "utf8");
export const step = (text) => console.log(`\n> ${text}`);

/** With `show`, the output goes to the terminal instead of being returned. */
export function run(command, args, { env, show = false } = {}) {
  return new Promise((resolve, reject) => {
    const stdio = ["ignore", show ? "inherit" : "pipe", show ? "inherit" : "pipe"];
    const child = spawn(command, args, { cwd: root, env: { ...process.env, ...env }, stdio });
    let output = "";
    let problem = "";
    child.stdout?.on("data", (chunk) => (output += chunk));
    child.stderr?.on("data", (chunk) => (problem += chunk));
    child.on("error", () => reject(new Stop(`não encontrei o programa ${command}`)));
    child.on("close", (code) => {
      if (code === 0) resolve(output.trim());
      else reject(new Stop(problem.trim() || output.trim() || `${command} falhou (${code})`));
    });
  });
}

export const npm = (args, options) => run(process.execPath, [process.env.npm_execpath, ...args], options);
const tauri = (args, options) => run(process.execPath, [join(root, "node_modules/@tauri-apps/cli/tauri.js"), ...args], options);

/** Lines that come from a pipe, which arrive all at once. */
let piped;

async function ask(question, { hidden = false } = {}) {
  if (hidden || !process.stdin.isTTY) process.stdout.write(question);
  if (!process.stdin.isTTY) {
    piped ??= createInterface({ input: process.stdin })[Symbol.asyncIterator]();
    const { value = "" } = await piped.next();
    console.log();
    return value.trim();
  }
  const output = hidden ? new Writable({ write: (_, __, done) => done() }) : process.stdout;
  const lines = createInterface({ input: process.stdin, output, terminal: true });
  const answer = await new Promise((resolve, reject) => {
    lines.on("SIGINT", () => reject(new Stop("cancelado")));
    lines.question(hidden ? "" : question, resolve);
  }).finally(() => lines.close());
  if (hidden) console.log();
  return hidden ? answer : answer.trim();
}

const numbers = (version) => version.split(".").map(Number);
function isNewer(one, other) {
  const [a, b] = [numbers(one), numbers(other)];
  const at = a.findIndex((number, at) => number !== b[at]);
  return at >= 0 && a[at] > b[at];
}

/** The same checks that the app makes before installing. */
export function checkSignature(installer, signature, publicKey, version) {
  const decode = (text) => Buffer.from(text, "base64");
  const key = decode(decode(publicKey).toString().split("\n")[1]);
  const [, main, comment, global] = decode(signature).toString().split(/\r?\n/);
  const signed = decode(main);
  const trusted = comment.replace("trusted comment: ", "");
  if (!key.subarray(2, 10).equals(signed.subarray(2, 10))) return "assinado com outra chave";
  // An Ed25519 key in the format that Node reads.
  const der = Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.subarray(10)]);
  const ed25519 = createPublicKey({ key: der, format: "der", type: "spki" });
  const hash = createHash("blake2b512").update(installer).digest();
  const rest = signed.subarray(10);
  if (!verify(null, hash, ed25519, rest)) return "a assinatura não é deste arquivo";
  if (!verify(null, Buffer.concat([rest, Buffer.from(trusted)]), ed25519, decode(global))) return "o comentário da assinatura foi alterado";
  if (!trusted.split("\t").includes(`version:${version}`)) return `a assinatura não é da versão ${version}`;
  return undefined;
}

/** Whether Defender complains, or nothing if it is not here to ask. */
async function isAccused(installer) {
  const program = join(process.env.ProgramFiles ?? "", "Windows Defender/MpCmdRun.exe");
  if (!existsSync(program)) return undefined;
  const args = ["-Scan", "-ScanType", "3", "-File", installer, "-DisableRemediation"];
  return run(program, args).then(() => false, () => true);
}

export async function chooseVersion(asked) {
  const current = JSON.parse(read(VERSION_FILES[0])).version;
  const tags = (await run("git", ["ls-remote", "--tags", "origin"])).match(/(?<=refs\/tags\/v)\d+\.\d+\.\d+$/gm) ?? [];
  const latest = tags.reduce((newest, tag) => (isNewer(tag, newest) ? tag : newest), "0.0.0");
  const [major, minor, patch] = numbers(current);
  // A version that was already written down but never published is still to be used.
  const version = asked ?? (isNewer(current, latest) ? current : `${major}.${minor}.${patch + 1}`);
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Stop(`${version} não é uma versão, como 0.1.3`);
  if (!isNewer(version, latest)) throw new Stop(`a versão precisa ser maior que a ${latest}, já publicada`);
  if (isNewer(current, version)) throw new Stop(`a versão precisa ser pelo menos a ${current}, do package.json`);
  return { version, current };
}

/** From `[VERSION] ["WHAT CHANGED"]`. */
export const readArguments = ([first, second]) =>
  /^\d+\.\d+\.\d+$/.test(first ?? "") ? { asked: first, text: second } : { text: first };

/** The commits since the last version, one per line. */
export async function changesSinceLast() {
  const last = await run("git", ["describe", "--tags", "--abbrev=0", "--match", "v*"]);
  const commits = (await run("git", ["log", "--reverse", "--format=- %s", `${last}..HEAD`])).split("\n");
  const changes = commits.filter((line) => line && !line.startsWith("- chore(desktop): versão"));
  if (!changes.length) throw new Stop(`nada mudou desde a ${last}`);
  return changes.join("\n");
}

/** Next to the key, and only this Windows account can open it. Asked for the first time. */
async function savedPassword() {
  const file = `${KEY}.password`;
  // Windows PowerShell does not load its own modules with the path of the newer one.
  const windows = (script, env) =>
    run("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", `$ErrorActionPreference = "Stop"; ${script}`], {
      env: { PSModulePath: undefined, PASSWORD_FILE: file, ...env },
    });
  if (existsSync(file)) {
    return windows(`[Console]::OutputEncoding = [Text.Encoding]::UTF8
      [Net.NetworkCredential]::new("", (Get-Content $env:PASSWORD_FILE | ConvertTo-SecureString)).Password`);
  }
  const password = await ask("Senha da chave, só desta vez: ", { hidden: true });
  await checkPassword(password);
  await windows("ConvertTo-SecureString $env:PASSWORD -AsPlainText -Force | ConvertFrom-SecureString | Set-Content $env:PASSWORD_FILE", {
    PASSWORD: password,
  });
  return password;
}

async function checkPassword(password) {
  const folder = mkdtempSync(join(tmpdir(), "backseat-release-"));
  try {
    const file = join(folder, "test");
    writeFileSync(file, "test");
    const env = { TAURI_SIGNING_PRIVATE_KEY_PATH: KEY, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password };
    // Both at once are refused.
    delete process.env.TAURI_SIGNING_PRIVATE_KEY;
    await tauri(["signer", "sign", file], { env });
  } catch {
    throw new Stop("a senha não abre a chave");
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

export function stopWith(error) {
  console.error(`\nParou: ${error instanceof Stop ? error.message : error.stack}`);
  process.exitCode = 1;
}

async function main() {
  const fast = process.argv.includes("--fast");
  const { asked, text } = readArguments(process.argv.slice(2).filter((argument) => argument !== "--fast"));
  step("Conferindo o repositório, o GitHub e o servidor");
  if (!existsSync(KEY)) throw new Stop(`a chave não está em ${KEY}`);
  const domain = existsSync(join(root, "infra/.env")) && /^DOMAIN=(\S+)/m.exec(read("infra/.env"))?.[1];
  if (!domain) throw new Stop("falta o DOMAIN em infra/.env");
  if ((await run("git", ["branch", "--show-current"])) !== "main") throw new Stop("vá para a main antes");
  if (await run("git", ["status", "--porcelain"])) throw new Stop("há mudanças sem commit");
  await run("git", ["fetch", "-q", "--tags", "origin", "main"]);
  if (await run("git", ["rev-list", "HEAD..origin/main"])) throw new Stop("a main do GitHub tem commits que faltam aqui");
  await run("gh", ["api", `repos/${REPOSITORY}`]);
  await run("docker", RELEASES, { env: SERVER_DOCKER });
  const { version, current } = await chooseVersion(asked);

  console.log(`Versão ${version}, para https://${domain}`);
  const notes = text ?? (fast ? await changesSinceLast() : await ask("O que mudou, em uma linha: "));
  if (!notes) throw new Stop("escreva o que mudou: aparece na Release");
  const password = fast ? await savedPassword() : await ask("Senha da chave: ", { hidden: true });
  await checkPassword(password);

  step("Testes rápidos");
  await npm(["run", "check"]);
  await npm(["test"]);

  let committed = false;
  try {
    if (version !== current) {
      await npm(["version", version, "-w", "@backseat/desktop", "--no-git-tag-version", "--ignore-scripts"]);
    }
    step("Gerando e assinando o instalador");
    await npm(["run", "installer"], {
      show: true,
      env: {
        VITE_SERVER: `https://${domain}`,
        TAURI_SIGNING_PRIVATE_KEY: KEY,
        TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password,
      },
    });
    const name = `Backseat_${version}_x64-setup.exe`;
    const path = join(root, "target/release/bundle/nsis", name);
    const installer = readFileSync(path);
    const signature = readFileSync(`${path}.sig`, "utf8").trim();

    step("Conferindo o instalador");
    const { pubkey } = JSON.parse(read("apps/desktop/src-tauri/tauri.conf.json")).plugins.updater;
    const problem = checkSignature(installer, signature, pubkey, version);
    if (problem) throw new Stop(problem);
    console.log("Assinatura: certa");
    const accused = await isAccused(path);
    console.log(`Defender: ${accused === undefined ? "não verificou" : accused ? "ACUSOU O ARQUIVO" : "nada encontrado"}`);

    console.log(`\nVersão ${version}: ${notes}`);
    if (fast) {
      if (accused) throw new Stop("o Defender acusou o instalador. Nada foi publicado");
    } else {
      const answer = await ask("Publicar para todos agora? Escreva sim: ");
      if (answer.toLowerCase() !== "sim") throw new Stop("nada foi publicado");
    }

    step("Publicando no GitHub");
    if (version !== current) await run("git", ["commit", "-qm", `chore(desktop): versão ${version}`, "--", ...VERSION_FILES]);
    committed = true;
    await run("git", ["push", "-q", "origin", "main"]);
    const commit = await run("git", ["rev-parse", "HEAD"]);
    const release = ["release", "create", `v${version}`, path, "--repo", REPOSITORY, "--target", commit];
    console.log(await run("gh", [...release, "--title", `Backseat ${version}`, "--notes", notes, ...(fast ? ["--latest=false"] : [])]));
    const published = await run("gh", ["api", `repos/${REPOSITORY}/releases/tags/v${version}`, "--jq", ".assets[].digest"]);
    if (published !== `sha256:${createHash("sha256").update(installer).digest("hex")}`) {
      throw new Stop("o arquivo no GitHub não é igual ao daqui. Nenhum app foi avisado");
    }

    if (fast) {
      step("Atualizando o servidor");
      await run("docker", [...SERVER, "up", "-d", "--build", "--wait"], { env: SERVER_DOCKER, show: true }).catch((error) => {
        throw new Stop(`${error.message}\nA Release existe, mas o servidor não foi atualizado e nenhum app foi avisado`);
      });
    }

    step(fast ? "Registrando a versão, segurada" : "Avisando os apps");
    const url = `https://github.com/${REPOSITORY}/releases/download/v${version}/${name}`;
    const offer = await run("docker", [...RELEASES, "add", ...(fast ? ["--hold"] : []), version, url, signature], { env: SERVER_DOCKER }).catch((error) => {
      throw new Stop(`${error.message}\nA Release existe, mas nenhum app foi avisado. O comando está no README, em Versões do app`);
    });
    console.log(offer);
    console.log(fast ? `\nPronto. A ${version} fica segurada até você liberar.` : `\nPronto. Quem abrir o app recebe a ${version}.`);
  } finally {
    if (!committed) await run("git", ["restore", "--", ...VERSION_FILES]);
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  // The build ends by itself with Ctrl+C, and then the version goes back to what it was.
  process.on("SIGINT", () => {});
  await main().catch(stopWith);
  process.stdin.unref?.();
}

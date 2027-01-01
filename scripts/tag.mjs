// Starts a release on GitHub with a single command: the next version, its commit and its tag.
// Usage: npm run tag [VERSION] ["WHAT CHANGED"]. Without them, it is the next patch, and the
// commits since the last version say what changed.
import {
  VERSION_FILES,
  Stop,
  changesSinceLast,
  chooseVersion,
  npm,
  readArguments,
  run,
  step,
  stopWith,
} from "./release.mjs";

const git = (...args) => run("git", args);

async function main() {
  const { asked, text } = readArguments(process.argv.slice(2));

  step("Conferindo o repositório");
  if ((await git("branch", "--show-current")) !== "main") throw new Stop("vá para a main antes");
  if (await git("status", "--porcelain")) throw new Stop("há mudanças sem commit");
  await git("fetch", "-q", "--tags", "origin", "main");
  if (await git("rev-list", "HEAD..origin/main")) throw new Stop("a main do GitHub tem commits que faltam aqui");
  const { version, current } = await chooseVersion(asked);
  const notes = text ?? (await changesSinceLast());

  // A tag cannot be taken back, so what is quick to check is checked here too.
  step("Testes rápidos");
  await npm(["run", "check"]);
  await npm(["test"]);

  step(`Enviando a ${version}`);
  if (version !== current) {
    await npm(["version", version, "-w", "@backseat/desktop", "--no-git-tag-version", "--ignore-scripts"]);
    await git("commit", "-qm", `chore(desktop): versão ${version}`, "--", ...VERSION_FILES);
  }
  await git("tag", "-a", `v${version}`, "-m", notes);
  try {
    await git("push", "-q", "--atomic", "origin", "main", `v${version}`);
  } catch (error) {
    await git("tag", "-d", `v${version}`);
    throw new Stop(`${error.message}\nNada foi enviado. Rode de novo para tentar a mesma versão`);
  }
  console.log(`${notes}\n\nPronto. O GitHub faz o resto, e a ${version} fica segurada até você liberar.`);
}

await main().catch(stopWith);

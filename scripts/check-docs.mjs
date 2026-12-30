// Finds what the docs mention and no longer exists: links, sections, repository paths and npm scripts.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, normalize } from "node:path";

const git = (...args) => execFileSync("git", args, { encoding: "utf8" }).split("\n").filter(Boolean);
const files = git("ls-files", "--cached", "--others", "--exclude-standard").filter(existsSync);
const known = new Set(files.flatMap((file) => file.split("/").map((_, at, all) => all.slice(0, at + 1).join("/"))));
const roots = new Set(files.filter((file) => file.includes("/")).map((file) => file.split("/")[0]));
const { scripts } = JSON.parse(readFileSync("package.json", "utf8"));

/** The id that GitHub gives to a title. */
const anchor = (title) => title.toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, "").replaceAll(" ", "-");

const problems = [];
const pages = files.filter((file) => file.endsWith(".md"));
for (const page of pages) {
  const text = readFileSync(page, "utf8");
  const check = (path, shown) => {
    const clean = normalize(path).replaceAll("\\", "/").replace(/\/$/, "");
    if (!known.has(clean)) problems.push(`${page}: ${shown} does not exist`);
  };
  for (const [, link] of text.matchAll(/\]\(([^)#\s]+)(?:#[^)]*)?\)/g)) {
    if (!/^[a-z]+:/.test(link)) check(join(dirname(page), link), link);
  }
  const anchors = [...text.matchAll(/^#+ (.+)$/gm)].map(([, title]) => anchor(title));
  for (const [, id] of text.matchAll(/\]\(#([^)]+)\)/g)) {
    if (!anchors.includes(id)) problems.push(`${page}: section #${id} does not exist`);
  }
  // Downloaded tools stay out of the repository.
  for (const [, path] of text.matchAll(/`([\w.-]+\/[\w./-]*)`/g)) {
    if (roots.has(path.split("/")[0]) && !path.includes("/.tools/")) check(path, path);
  }
  for (const [, name] of text.matchAll(/npm run ([\w:-]+)/g)) {
    if (!scripts[name]) problems.push(`${page}: "npm run ${name}" does not exist`);
  }
}
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`${pages.length} documents checked`);

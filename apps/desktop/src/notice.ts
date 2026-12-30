import "./notice.css";

import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

import type { NoticeTexts } from "./notice-texts.ts";

const texts: NoticeTexts = JSON.parse(new URLSearchParams(location.search).get("texts") ?? "{}");
const notice = document.body.appendChild(document.createElement("div"));

function show(paused: boolean) {
  const title = document.createElement("strong");
  title.textContent = paused ? texts.paused : texts.live;
  const source = document.createElement("span");
  source.textContent = texts.source;
  const shortcut = document.createElement("kbd");
  shortcut.textContent = texts.shortcut;
  const action = document.createElement("span");
  action.append(shortcut, ` ${paused ? texts.resume : texts.pause}`);
  notice.dataset.paused = String(paused);
  notice.replaceChildren(title, source, action);
}

show(texts.startsPaused);
void getCurrentWebviewWindow().listen<boolean>("paused", ({ payload }) => show(payload));

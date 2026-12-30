import "@backseat/ui/styles.css";

import { I18nProvider, LanguageSwitch } from "@backseat/ui";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./app.tsx";

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no root");
createRoot(root).render(
  <StrictMode>
    <I18nProvider>
      <App />
      <LanguageSwitch />
    </I18nProvider>
  </StrictMode>,
);

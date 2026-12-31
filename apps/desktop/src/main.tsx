import "@backseat/ui/styles.css";
import "./styles.css";

import { I18nProvider } from "@backseat/ui";
import { StrictMode, useLayoutEffect, useState } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./app.tsx";
import { preventReload } from "./no-reload.ts";
import { loadPreferences, savePreferences } from "./preferences.ts";

function Root() {
  const [preferences, setPreferences] = useState(loadPreferences);
  // Before painting, so that the other theme never shows.
  useLayoutEffect(() => {
    savePreferences(preferences);
    document.documentElement.dataset.glass = preferences.glass ? "on" : "off";
    document.documentElement.dataset.theme = preferences.theme;
  }, [preferences]);
  return (
    <I18nProvider locale={preferences.locale}>
      <App
        preferences={preferences}
        onPreferences={(change) => setPreferences((before) => ({ ...before, ...change }))}
      />
    </I18nProvider>
  );
}

if (!import.meta.env.DEV) preventReload();

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no root");
createRoot(root).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);

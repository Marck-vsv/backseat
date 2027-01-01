import "./landing.css";

import { I18nProvider } from "@backseat/ui";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { Download } from "./download.tsx";
import { Landing } from "./landing.tsx";

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no root");
createRoot(root).render(
  <StrictMode>
    <I18nProvider>
      {location.pathname === "/download" ? <Download /> : <Landing />}
    </I18nProvider>
  </StrictMode>,
);

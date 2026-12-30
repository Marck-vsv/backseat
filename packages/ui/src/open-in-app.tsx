import { useEffect, useState } from "react";

import { useI18n } from "./i18n.tsx";

const PATIENCE = 2000;

/** The app only exists for Windows, and the browser does not tell if it is installed. */
export function OpenInApp({ code }: { code: string }) {
  const { t } = useI18n();
  const [clicked, setClicked] = useState(0);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (!clicked) return;
    const timer = setTimeout(() => setFailed(document.hasFocus()), PATIENCE);
    return () => clearTimeout(timer);
  }, [clicked]);
  if (!navigator.userAgent.includes("Windows")) return null;
  return (
    <>
      <a
        className="open-in-app"
        href={`backseat://${code}`}
        onClick={() => {
          setFailed(false);
          setClicked((count) => count + 1);
        }}
      >
        {t("open_in_app")}
      </a>
      {failed && <p role="status">{t("open_in_app_failed")}</p>}
    </>
  );
}

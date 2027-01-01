import { useI18n } from "@backseat/ui";
import { useEffect, useState } from "react";

import { Footer, Header } from "./landing.tsx";
import { Icon, WindowsLogo } from "./parts.tsx";

/** The API answers with the installer itself, so the page stays where it is. */
const INSTALLER = "/api/download";

export function Download() {
  const { t } = useI18n();
  const [started, setStarted] = useState(false);
  useEffect(() => {
    document.title = t("landing_download_title");
  }, [t]);
  return (
    <div className="landing download" id="topo">
      <Header />
      <main className="wrap opening">
        <div className="opening-top">
          <div className="opening-title">
            <h1>
              {t("landing_download_heading")}
              <br />
              <span>Backseat</span>
            </h1>
            <p>{t("landing_download_text")}</p>
          </div>
          <div className="opening-side">
            <a className="button button-gold" href={INSTALLER} download onClick={() => setStarted(true)}>
              <WindowsLogo />
              {t("landing_download")}
            </a>
            <p className="opening-free">{t("landing_free")}</p>
            <div className="download-retry" role="status">
              {/* Without `download`, which some browsers and extensions block. */}
              {started && <a href={INSTALLER}>{t("landing_download_retry")}</a>}
            </div>
            <div className="ending-warning">
              <Icon name="info" size={22} />
              <span>
                <strong>{t("landing_warning")}</strong> {t("landing_warning_text")}
              </span>
            </div>
          </div>
        </div>
      </main>
      <Footer />
    </div>
  );
}

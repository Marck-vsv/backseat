import { useEffect, useId, useRef } from "react";

import { useI18n } from "./i18n.tsx";

export function Encryption({ onClose }: { onClose(): void }) {
  const { t } = useI18n();
  const dialog = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);
  return (
    <dialog ref={dialog} className="dialog" aria-labelledby={id} onCancel={onClose}>
      <div className="dialog-title">
        <h2 id={id}>{t("encryption")}</h2>
        <button type="button" onClick={onClose}>
          {t("close")}
        </button>
      </div>
      <p className="dialog-lead">{t("encryption_text")}</p>
      <h3>{t("encryption_limits")}</h3>
      <ul>
        <li>{t("encryption_record")}</li>
        <li>{t("encryption_metadata")}</li>
        <li>{t("encryption_server")}</li>
        <li>{t("encryption_device")}</li>
      </ul>
      <p className="dialog-note">{t("encryption_rotation")}</p>
    </dialog>
  );
}

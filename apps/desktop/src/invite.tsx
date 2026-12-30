import { CodeBubble, useI18n } from "@backseat/ui";
import { useId } from "react";

import { Modal } from "./modal.tsx";

interface InviteProps {
  code: string;
  link: string;
  onCopy(): void;
  onClose(): void;
}

export function Invite({ code, link, onCopy, onClose }: InviteProps) {
  const { t } = useI18n();
  const id = useId();
  return (
    <Modal title={t("invite_title")} onClose={onClose}>
      <CodeBubble code={code} size="large" />
      <div className="field">
        <label htmlFor={id}>{t("invite_link")}</label>
        <div className="invite-link">
          <input id={id} type="text" readOnly value={link} />
          <button className="filled" type="button" onClick={onCopy}>
            {t("room_copy")}
          </button>
        </div>
      </div>
      <p>{t("invite_warning")}</p>
    </Modal>
  );
}

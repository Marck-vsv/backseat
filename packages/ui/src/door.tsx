import type { ReactNode } from "react";

import { useI18n } from "./i18n.tsx";
import { Logo } from "./icons.tsx";
import { LivingRoom } from "./scene.tsx";

/** What someone sees while outside the room. */
export function Door({ code, children }: { code?: string | undefined; children: ReactNode }) {
  return (
    <main className="door">
      <LivingRoom />
      <div className="door-card">
        <div className="brand">
          <Logo />
          Backseat
        </div>
        {code && <CodeBubble code={code} />}
        {children}
      </div>
    </main>
  );
}

interface DoorMessageProps {
  title: string;
  text?: string | undefined;
  children?: ReactNode;
}

export function DoorMessage({ title, text, children }: DoorMessageProps) {
  return (
    <div className="door-message" role="status">
      <h1>{title}</h1>
      {text && <p>{text}</p>}
      {children}
    </div>
  );
}

export function ReceivingKeys({ code }: { code?: string | undefined }) {
  const { t } = useI18n();
  return (
    <Door code={code}>
      <DoorMessage title={t("keys_title")} text={t("keys_text")} />
    </Door>
  );
}

export function RoomClosed({ code }: { code?: string | undefined }) {
  const { t } = useI18n();
  return (
    <Door code={code}>
      <DoorMessage title={t("closed_title")} text={t("closed_text")} />
    </Door>
  );
}

type BubbleSize = "small" | "medium" | "large";

export function CodeBubble({ code, size }: { code: string; size?: BubbleSize }) {
  const { t } = useI18n();
  return (
    <div className="bubble" data-size={size}>
      <span className="bubble-tail" aria-hidden="true" />
      <div className="bubble-label">{t("room")}</div>
      <div className="bubble-code">{code.replace("-", " ")}</div>
    </div>
  );
}

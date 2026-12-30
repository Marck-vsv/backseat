import { useI18n } from "@backseat/ui";
import { type ReactNode, useEffect, useId, useRef } from "react";

interface OverlayProps {
  className: string;
  labelledBy: string;
  onClose(): void;
  children: ReactNode;
}

export function Overlay({ className, labelledBy, onClose, children }: OverlayProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);
  return (
    <dialog
      ref={dialog}
      className={`overlay ${className}`}
      aria-labelledby={labelledBy}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      {/* It covers the title bar, and the window still has to move. */}
      <div className="overlay-drag" data-tauri-drag-region />
      {children}
    </dialog>
  );
}

interface ModalProps {
  title: string;
  onClose(): void;
  children: ReactNode;
}

export function Modal({ title, onClose, children }: ModalProps) {
  const { t } = useI18n();
  const id = useId();
  return (
    <Overlay className="modal" labelledBy={id} onClose={onClose}>
      <div className="modal-card">
        <div className="modal-title">
          <h2 id={id}>{title}</h2>
          <button className="outlined" type="button" onClick={onClose}>
            {t("close")}
          </button>
        </div>
        {children}
      </div>
    </Overlay>
  );
}

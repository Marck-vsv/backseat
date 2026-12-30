import { useEffect, useRef } from "react";

const TIME = 2600;

interface ToastProps {
  /** A new object shows again, even with the same text. */
  toast: { text: string };
  onDone(): void;
}

export function Toast({ toast, onDone }: ToastProps) {
  const done = useRef(onDone);
  done.current = onDone;
  const element = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // Shown last, it stays above an open dialog.
    element.current?.hidePopover();
    element.current?.showPopover();
    let timer: ReturnType<typeof setTimeout>;
    // Time only counts once the person comes back from the game.
    const count = () => {
      timer = setTimeout(() => done.current(), TIME);
    };
    if (document.hasFocus()) count();
    else addEventListener("focus", count, { once: true });
    return () => {
      clearTimeout(timer);
      removeEventListener("focus", count);
    };
  }, [toast]);
  return (
    <div ref={element} className="toast" role="status" popover="manual">
      {toast.text}
    </div>
  );
}

type Keys = Pick<KeyboardEvent, "key" | "ctrlKey">;

export const isReload = ({ key, ctrlKey }: Keys) =>
  key === "F5" || (ctrlKey && key.toLowerCase() === "r");

/** The window is a page, and reloading it would take the person out of the room and end their
 * transmission. */
export function preventReload(): void {
  addEventListener("keydown", (event) => {
    if (isReload(event)) event.preventDefault();
  });
  // Its menu can reload too. In a text field there is only copy and paste.
  addEventListener("contextmenu", (event) => {
    const onText = event.target instanceof Element && event.target.matches("input[type=text]");
    if (!onText) event.preventDefault();
  });
}

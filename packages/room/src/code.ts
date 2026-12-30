const LENGTH = 8;

/** Formats a code while it is typed. The API decides if it is valid. */
export function formatCode(typed: string): string {
  const letters = typed.toUpperCase().replace(/[^0-9A-Z]/g, "").slice(0, LENGTH);
  return letters.length > 4 ? `${letters.slice(0, 4)}-${letters.slice(4)}` : letters;
}

export const isComplete = (code: string) => code.length === LENGTH + 1;

/** Takes a code or a whole pasted link. */
export function readCode(text: string): string {
  const link = /\/([0-9a-z]{4}-?[0-9a-z]{4})\/?(?:[?#].*)?$/i.exec(text.trim());
  return formatCode(link?.[1] ?? text);
}

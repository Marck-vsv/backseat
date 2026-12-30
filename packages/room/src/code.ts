/** Takes a code or a whole pasted link. The API decides if the code is valid. */
export function readCode(text: string): string | undefined {
  const found = /(?:^|\/)([0-9a-z]{4})[-\s]*([0-9a-z]{4})\/?(?:[?#].*)?$/i.exec(text.trim());
  return found ? `${found[1]}-${found[2]}`.toUpperCase() : undefined;
}

export const WEB_URL: string;
export const API_URL: string;
export function startServices(webCommand: "dev" | "preview"): Promise<() => void>;

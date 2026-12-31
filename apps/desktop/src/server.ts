/** Address of the page that friends open. Chosen when the app is built. */
const SERVER: string = import.meta.env.VITE_SERVER ?? "http://127.0.0.1:5173";

/** In development, Vite passes the requests on. */
export const API_URL = import.meta.env.DEV ? "/api" : `${SERVER}/api`;

export const roomLink = (code: string) => `${SERVER}/join/${code}`;

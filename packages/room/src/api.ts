import type {
  CreateRoom,
  ErrorBody,
  ErrorCode,
  JoinRoom,
  Joined,
  Media,
  Session,
} from "@backseat/api-types";

export type RoomError = ErrorCode | "unreachable" | "unsupported";

export class ApiError extends Error {
  readonly code: RoomError;

  constructor(code: RoomError) {
    super(code);
    this.name = "ApiError";
    this.code = code;
  }
}

export const createRoom = (apiUrl: string, body: CreateRoom) =>
  post<Joined>(`${apiUrl}/rooms`, body);

export const joinRoom = (apiUrl: string, body: JoinRoom) =>
  post<Joined>(`${apiUrl}/rooms/join`, body);

export const renewMedia = (apiUrl: string, session_token: string) =>
  post<Media>(`${apiUrl}/rooms/media`, { session_token } satisfies Session);

async function post<Answer>(url: string, body: object): Promise<Answer> {
  let response: Response;
  try {
    response = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
  } catch {
    throw new ApiError("unreachable");
  }
  // A proxy answers with something else when the API is down.
  const content: unknown = await response.json().catch(() => undefined);
  if (response.ok && content) {
    return content as Answer;
  }
  throw new ApiError((content as ErrorBody | undefined)?.code ?? "unreachable");
}

/** `keepalive` lets it finish even while the page closes. */
export async function leaveRoom(apiUrl: string, session_token: string): Promise<void> {
  const body: Session = { session_token };
  await fetch(`${apiUrl}/rooms/leave`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    keepalive: true,
  }).catch(() => {
    // The API notices the absence by itself.
  });
}

export const toBase64 = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes));

export const fromBase64 = (text: string) =>
  Uint8Array.from(atob(text), (letter) => letter.charCodeAt(0));

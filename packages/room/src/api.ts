import type { ErrorBody, ErrorCode, JoinRoom, Joined, LeaveRoom } from "@backseat/api-types";

export type RoomError = ErrorCode | "unreachable" | "tampered" | "unsupported";

export class ApiError extends Error {
  readonly code: RoomError;

  constructor(code: RoomError) {
    super(code);
    this.name = "ApiError";
    this.code = code;
  }
}

export async function joinRoom(apiUrl: string, body: JoinRoom): Promise<Joined> {
  let response: Response;
  try {
    response = await fetch(`${apiUrl}/rooms/join`, {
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
    return content as Joined;
  }
  throw new ApiError((content as ErrorBody | undefined)?.code ?? "unreachable");
}

/** `keepalive` lets it finish even while the page closes. */
export function leaveRoom(apiUrl: string, session_token: string): void {
  const body: LeaveRoom = { session_token };
  fetch(`${apiUrl}/rooms/leave`, {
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

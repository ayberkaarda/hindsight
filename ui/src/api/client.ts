import { z } from "zod";
import type { ApiError } from "../bindings/ApiError.ts";
import type { MessageKey } from "../i18n/index.ts";
import { errorShape } from "./shapes.ts";

const storageKey = "hindsight.token";

/**
 * Takes the token out of the address, so that it does not stay in the history,
 * and keeps it for reloads of this tab.
 */
export function takeToken(): string {
  const token = new URLSearchParams(location.hash.slice(1)).get("token");
  if (token === null) return sessionStorage.getItem(storageKey) ?? "";
  sessionStorage.setItem(storageKey, token);
  history.replaceState(null, "", location.pathname);
  return token;
}

/**
 * An address opened in a tab that shows the page already changes only the part
 * after the `#`, which loads nothing. Its token can belong to another server.
 */
export function onNewToken(reload: () => void): void {
  addEventListener("hashchange", () => {
    if (!new URLSearchParams(location.hash.slice(1)).has("token")) return;
    takeToken();
    reload();
  });
}

/** A failed request with the key of the text that explains it. */
export class RequestError extends Error {
  override readonly name = "RequestError";
  constructor(
    readonly code: ApiError["code"] | "unreachable" | "unreadable",
    readonly messageKey: MessageKey,
    readonly details: Record<string, string> = {},
    options?: ErrorOptions,
  ) {
    super(code, options);
  }
}

/**
 * Asks the server and checks the shape of the answer. With a body it is sent
 * as a question. Aborting also ends the work on the server.
 */
export async function request<T>(
  token: string,
  path: string,
  shape: z.ZodType<T>,
  { signal, body: question }: { signal?: AbortSignal | undefined; body?: unknown } = {},
): Promise<T> {
  let response: Response;
  let body: unknown;
  try {
    response = await fetch(`/api/${path}`, {
      headers: {
        authorization: `Bearer ${token}`,
        ...(question !== undefined && { "content-type": "application/json" }),
      },
      ...(question !== undefined && { method: "POST", body: JSON.stringify(question) }),
      ...(signal && { signal }),
    });
  } catch (cause) {
    if (signal?.aborted) throw cause;
    throw new RequestError("unreachable", "error.unreachable", {}, { cause });
  }
  try {
    body = await response.json();
    if (response.ok) return shape.parse(body);
    const { code, messageKey, details } = errorShape.parse(body);
    throw new RequestError(code, messageKey, details);
  } catch (cause) {
    if (cause instanceof RequestError || signal?.aborted) throw cause;
    throw new RequestError("unreadable", "error.unreadable", {}, { cause });
  }
}

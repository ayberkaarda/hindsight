import { z } from "zod";
import type { ApiError } from "../bindings/ApiError.ts";
import { isMessageKey, type MessageKey } from "../i18n/index.ts";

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

const errorBody = z.object({
  code: z.enum(["foreign_host", "foreign_origin", "bad_token", "unknown_endpoint", "no_recording"]),
  messageKey: z.string().refine(isMessageKey),
  details: z.record(z.string(), z.string()),
}) satisfies z.ZodType<Omit<ApiError, "messageKey" | "details">>;

/** Asks the server and checks the shape of the answer. */
export async function get<T>(token: string, path: string, shape: z.ZodType<T>, signal?: AbortSignal): Promise<T> {
  let response: Response;
  let body: unknown;
  try {
    response = await fetch(`/api/${path}`, {
      headers: { authorization: `Bearer ${token}` },
      ...(signal && { signal }),
    });
  } catch (cause) {
    if (signal?.aborted) throw cause;
    throw new RequestError("unreachable", "error.unreachable", {}, { cause });
  }
  try {
    body = await response.json();
    if (response.ok) return shape.parse(body);
    const { code, messageKey, details } = errorBody.parse(body);
    throw new RequestError(code, messageKey, details);
  } catch (cause) {
    if (cause instanceof RequestError || signal?.aborted) throw cause;
    throw new RequestError("unreadable", "error.unreadable", {}, { cause });
  }
}

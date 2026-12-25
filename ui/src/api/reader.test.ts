import { afterEach, expect, it, vi } from "vitest";
import { Reader } from "./reader.ts";

const { signal } = new AbortController();

/** A server that gives everybody the same answer. */
function serve(body: unknown) {
  const fetch = vi.fn<(path: string, options: RequestInit) => Promise<Response>>(() =>
    Promise.resolve(Response.json(body)),
  );
  vi.stubGlobal("fetch", fetch);
  return () => fetch.mock.calls.map(([path]) => path.replace("/api/", ""));
}

afterEach(() => {
  vi.unstubAllGlobals();
});

it("keeps an answer, but only for the same question", async () => {
  const asked = serve([]);
  const reader = new Reader("secret");
  await reader.variables(5, 0);
  await reader.variables(5, 0);
  await reader.variables(5, 1);
  await reader.variables(6, 0);
  expect(asked()).toEqual(["variables?tick=5&frame=0", "variables?tick=5&frame=1", "variables?tick=6&frame=0"]);
});

it("tells places in the memory apart", async () => {
  const asked = serve({ size: 9, start: 0, bytes: "" });
  const reader = new Reader("secret");
  await reader.memory(5, 0, 4);
  await reader.memory(5, 1, 4);
  await reader.memory(5, 1, 1);
  await reader.memory(6, 1, 1);
  await reader.memory(5, 0, 4);
  expect(asked()).toHaveLength(4);
});

it("does not keep a failed answer", async () => {
  const asked = serve({});
  const reader = new Reader("secret");
  await expect(reader.state(5)).rejects.toThrow("unreadable");
  serve({ tick: 5, frames: [], depth: 0, access: null });
  await expect(reader.state(5)).resolves.toMatchObject({ tick: 5 });
  expect(asked()).toHaveLength(1);
});

it("sends a question with its id, tick and breakpoints", async () => {
  const fetch = vi.fn<(path: string, options: RequestInit) => Promise<Response>>(() =>
    Promise.resolve(Response.json({ tick: 1, reached: "found", place: null, replayed: [], skipped: 0 })),
  );
  vi.stubGlobal("fetch", fetch);
  const action = { kind: "step", step: "run", breakpoints: [{ file: "a.c", line: 3 }] } as const;
  await new Reader("secret").jump("x", 7, { ...action, breakpoints: [...action.breakpoints] }, signal);
  const [, options] = fetch.mock.calls[0] ?? [];
  expect(JSON.parse(options?.body as string)).toEqual({ id: "x", tick: 7, action });
  expect(options?.headers).toMatchObject({ authorization: "Bearer secret" });
});

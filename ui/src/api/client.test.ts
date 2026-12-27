import { afterEach, describe, expect, it, vi } from "vitest";
import { z } from "zod";
import { onNewToken, request, takeToken } from "./client.ts";

const answer = (status: number, body: string) =>
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(body, { status })));

afterEach(() => {
  vi.unstubAllGlobals();
  sessionStorage.clear();
});

describe("the token", () => {
  it("leaves the address and survives a reload", () => {
    history.replaceState(null, "", "/#token=abc");
    expect(takeToken()).toBe("abc");
    expect(location.hash).toBe("");
    expect(takeToken()).toBe("abc");
  });

  it("is taken from an address that is opened in the same tab", () => {
    const reload = vi.fn();
    onNewToken(reload);
    history.replaceState(null, "", "/#other");
    dispatchEvent(new Event("hashchange"));
    expect(reload).not.toHaveBeenCalled();
    history.replaceState(null, "", "/#token=new");
    dispatchEvent(new Event("hashchange"));
    expect(reload).toHaveBeenCalledOnce();
    expect(location.hash).toBe("");
    expect(takeToken()).toBe("new");
  });

  it("is empty without a start address", () => {
    expect(takeToken()).toBe("");
  });
});

describe("a request", () => {
  it("returns a checked answer", async () => {
    answer(200, '{"ticks":3}');
    await expect(request("t", "x", z.object({ ticks: z.number() }))).resolves.toEqual({ ticks: 3 });
  });

  it("keeps the code of the server", async () => {
    answer(404, '{"code":"no_recording","messageKey":"error.noRecording","details":{}}');
    await expect(request("t", "x", z.unknown())).rejects.toMatchObject({ code: "no_recording" });
  });

  it.each([
    [200, "{}"],
    [200, "not json"],
    [500, "{}"],
  ])("refuses a strange answer (%i, %s)", async (status, body) => {
    answer(status, body);
    await expect(request("t", "x", z.object({ ticks: z.number() }))).rejects.toMatchObject({ code: "unreadable" });
  });

  it("says when the server is gone", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("failed")));
    await expect(request("t", "x", z.unknown())).rejects.toMatchObject({ code: "unreachable" });
  });
});

it("sends a question as JSON", async () => {
  answer(200, "3");
  await request("t", "jump", z.number(), { body: { tick: 3 } });
  expect(fetch).toHaveBeenCalledWith("/api/jump", {
    method: "POST",
    body: '{"tick":3}',
    headers: { authorization: "Bearer t", "content-type": "application/json" },
  });
});

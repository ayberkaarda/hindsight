import type { Page } from "@playwright/test";
import type { Overview } from "../src/bindings/Overview.ts";
import type { SourceView } from "../src/bindings/SourceView.ts";
import type { StateView } from "../src/bindings/StateView.ts";
import type { VariableView } from "../src/bindings/VariableView.ts";
import { expect, openCrash, test, tick, title } from "./hindsight.ts";

const wrong = "Something went wrong in the server. Its terminal shows more.";
const region = (page: Page, name: string) => page.getByRole("region", { name, exact: true });

/** Lets a kind of request fail from now on. */
const fail = (page: Page, path: string) =>
  page.route(`**/api/${path}`, (route) =>
    route.fulfill({ status: 500, json: { code: "internal", messageKey: "error.internal", details: {} } }),
  );
/** Lets a kind of request wait for ever. */
const hang = (page: Page, path: string) => page.route(`**/api/${path}`, () => undefined);

/** Changes the answers to a kind of request. */
const change = <T>(page: Page, path: string, edit: (answer: T) => T) =>
  page.route(`**/api/${path}`, async (route) => {
    // The server may end while the last requests are still running.
    const response = await route.fetch().catch(() => null);
    if (response) await route.fulfill({ response, json: edit((await response.json()) as T) });
  });

test("a program that returned has an end without a function", async ({ page, serve }) => {
  const failed: string[] = [];
  page.on("response", (response) => {
    if (!response.ok()) failed.push(response.url());
  });
  await page.goto(await serve("ended"));
  await page.getByRole("button", { name: "Go to the end" }).click();
  await expect(title(page)).toHaveText("The program ran to its end");
  await expect(page.getByRole("heading", { name: "The program has ended" })).toBeVisible();
  await expect(region(page, "Call stack")).toContainText("No function is running.");
  await expect(page.getByText("No function is running, so there are no variables.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Out, back" })).toBeDisabled();
  await page.keyboard.press("Control+Shift+F11");
  await expect(page.getByText("The program has ended, so there is no function to leave.")).toBeVisible();
  await page.keyboard.press("i");
  await expect(page.getByText("so there is no code to show")).toBeVisible();
  await page.waitForLoadState("networkidle");
  expect(failed).toEqual([]);
  await page.keyboard.press("i");
  await page.getByRole("button", { name: "Line back" }).click();
  await expect(title(page)).toHaveText(/^_start\(\)/);

  // One step of the slider is never less than one tick.
  await page.keyboard.press("Home");
  await page.getByRole("slider", { name: "Position in the recording" }).focus();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(tick(page)).toHaveValue("2");
});

test("the lane of lines names the current function", async ({ page, serve }) => {
  await page.goto(await serve("ended"));
  await page.getByRole("button", { name: "Go to the end" }).click();
  await page.keyboard.press(",");
  await expect(page.getByRole("list", { name: "line _start()" })).toBeVisible();
});

test("a breakpoint on a line without code can be removed", async ({ page, serve }) => {
  const address = await serve("demo");
  await openCrash(page, address);
  await page.locator(".cm-gutterElement", { hasText: /^48$/ }).click();
  await expect(page.locator(".cm-gutterElement.breakpoint")).toHaveText("48");
  const move = () =>
    page.evaluate(() => {
      for (const [key, value] of Object.entries(localStorage)) {
        localStorage.setItem(key, String(value).replace('"line":48', '"line":32'));
      }
    });
  await move();
  await page.reload();
  await page.getByRole("button", { name: "Go to the crash" }).click();
  await page.locator(".cm-gutterElement.breakpoint", { hasText: "32" }).click();
  await expect(page.locator(".cm-gutterElement.breakpoint")).toHaveCount(0);

  // It does not keep a run from starting either.
  await page.locator(".cm-gutterElement", { hasText: /^48$/ }).click();
  await move();
  await page.reload();
  await page.getByRole("button", { name: "Go to the crash" }).click();
  await page.keyboard.press("Shift+F5");
  await expect(tick(page)).toHaveValue("0");
});

test("old bytes are marked until the new ones are there", async ({ page, serve }) => {
  await openCrash(page, await serve("demo"));
  await page.keyboard.press("m");
  const memory = region(page, "Memory");
  await expect(memory.getByText("botc", { exact: true })).toBeVisible();
  await expect(memory).toHaveAttribute("aria-busy", "false");
  await hang(page, "memory*");
  await page.keyboard.press(",");
  await expect(memory).toHaveAttribute("aria-busy", "true");
  await expect(memory.getByText("Still showing tick 831,209,171")).toBeVisible();
  // At another address there is nothing to show at all.
  await page.getByRole("textbox", { name: "Address" }).fill("0x100");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "4 bytes at 0x00000100" })).toBeVisible();
  await expect(memory.getByText("botc", { exact: true })).toBeHidden();
});

test("the arrow keys in the memory do not wait for the server", async ({ page, serve }) => {
  await openCrash(page, await serve("demo"));
  await page.keyboard.press("m");
  await page.getByRole("textbox", { name: "Address" }).fill("0x1000");
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: /^0x00001000, / }).focus();
  await page.route("**/api/memory*", async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 150));
    await route.continue().catch(() => undefined);
  });
  for (let count = 0; count < 20; count += 1) await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("heading", { name: "4 bytes at 0x00001140" })).toBeVisible();
  await expect(page.getByRole("button", { name: /^0x00001140, / })).toBeFocused();
});

test("the address field takes the last byte, and Escape only empties it", async ({ page, serve }) => {
  await openCrash(page, await serve("demo"));
  await page.keyboard.press("m");
  const field = page.getByRole("textbox", { name: "Address" });
  await field.fill("0x26ffff");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "4 bytes at 0x0026fffc" })).toBeVisible();
  await expect(region(page, "Memory").getByText("As a pointer")).toBeVisible();
  await field.fill("zz");
  await page.keyboard.press("Escape");
  await expect(field).toHaveValue("0x0026fffc");
  await expect(region(page, "Memory")).toBeVisible();
});

test("failed requests are not explained as something else", async ({ page, serve }) => {
  await fail(page, "source/*");
  await openCrash(page, await serve("demo"));
  await expect(page.getByRole("heading", { name: "The source could not be loaded" })).toBeVisible();
  await expect(page.getByText(wrong)).toBeVisible();

  await fail(page, "memory*");
  await page.keyboard.press("w");
  await expect(title(page)).toHaveText(/^Line 38 in find\(\) wrote n/);
  await expect(region(page, "value")).toContainText(wrong);
  await expect(page.getByText("from outside of the program")).toBeHidden();
  const lanes = region(page, "Values, tick by tick");
  await expect(lanes).toContainText(wrong);
  await expect(lanes).toHaveClass(/stale/);
});

test("the internals show one tick at a time", async ({ page, serve }) => {
  await openCrash(page, await serve("demo"));
  await page.keyboard.press("i");
  await expect(page.getByRole("heading", { name: "Bytecode of find()" })).toBeVisible();
  await hang(page, "internals*");
  await page.keyboard.press("Control+Shift+F11");
  await expect(title(page)).toHaveText(/^count_word\(\), line 58/);
  await expect(page.getByText("Still showing tick 831,209,171")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Bytecode of find()" })).toBeVisible();
  await fail(page, "internals*");
  await page.keyboard.press(",");
  await expect(page.getByText(wrong)).toBeVisible();
});

test("keys without a use on the first page stay with the browser", async ({ page, serve }) => {
  await page.setViewportSize({ width: 800, height: 400 });
  await page.goto(await serve("demo"));
  await expect(title(page)).toHaveText(/find\(\)/);
  const top = () => page.evaluate(() => scrollY);
  await page.keyboard.press("End");
  await expect.poll(top).toBeGreaterThan(0);
  await page.keyboard.press("Home");
  await expect.poll(top).toBe(0);
  /** Whether the page keeps a key from the browser */
  const taken = (key: string) =>
    page.evaluate((key) => !document.body.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true })), key);
  expect(await taken("F5")).toBe(false);
  await page.getByRole("button", { name: "Go to the crash" }).click();
  await expect(tick(page)).toBeVisible();
  expect(await taken("F5")).toBe(true);
});

test("a long name of the program fits a phone", async ({ page, serve }) => {
  await change<Overview>(page, "recording", (overview) => ({ ...overview, name: `${"name".repeat(25)}.wasm` }));
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(await serve("demo"));
  const excess = () => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  await expect(title(page)).toHaveText(/find\(\)/);
  expect(await excess()).toBe(0);
  await page.getByRole("button", { name: "Go to the crash" }).click();
  await expect(title(page)).toHaveText(/^Trap in find/);
  expect(await excess()).toBe(0);
});

test("the first page tells what failed and tries again", async ({ page, serve }) => {
  await fail(page, "profile*");
  await page.goto(await serve("demo"));
  await expect(page.getByText(wrong)).toBeVisible();
  await expect(page.getByText("could not be read", { exact: true })).toBeVisible();
  await page.unroute("**/api/profile*");
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByText(wrong)).toBeHidden();
  // A long list tells how much it leaves out.
  await expect(page.getByText("vol7.txt", { exact: true }).last()).toBeHidden();
  const files = page.locator("dd", { hasText: "with everything it read" });
  await files.getByRole("button", { name: "and 3 more" }).click();
  await expect(files).toContainText("vol1.txt vol2.txt vol3.txt vol4.txt vol5.txt vol6.txt vol7.txt");
});

test("the focus stays in the page when a button goes away", async ({ page, serve }) => {
  await openCrash(page, await serve("demo"));
  await expect(title(page)).toBeFocused();
  await page.keyboard.press(",");
  const forward = page.getByRole("button", { name: "One tick forward" });
  await forward.focus();
  await page.keyboard.press("Enter");
  await expect(tick(page)).toHaveValue("831,209,171");
  await expect(forward).toBeDisabled();
  await expect(forward).toBeFocused();
  await page.keyboard.press("F10");
  await page.getByRole("button", { name: "Close" }).focus();
  await page.keyboard.press("Enter");
  await expect(title(page)).toBeFocused();
});

test("names cannot turn the text around them", async ({ page, serve }) => {
  await change<StateView>(page, "state*", (state) => ({
    ...state,
    frames: state.frames.map((frame) => ({ ...frame, function: `a\u202e${frame.function}` })),
  }));
  await change<SourceView>(page, "source/*", (source) => ({ ...source, text: source.text.replace("n->word[0]", "\u202an\u2068") }));
  await page.goto(await serve("demo"));
  await page.getByRole("button", { name: "Go to the crash" }).click();
  await expect(title(page)).toHaveText("Trap in a\ufffdfind(), line 36: read outside memory");
  await expect(region(page, "Call stack")).toContainText("a\ufffdcount_word");
  await expect(page.locator(".cm-line.trap")).toContainText("\ufffdn\ufffd");
  await expect(page.locator("body")).not.toContainText("\u202e");
});

test("20,000 variables and 100,000 lines do not block the page", async ({ page, serve }) => {
  const lines = 100_000;
  await change<VariableView[]>(page, "variables*", ([first]) =>
    first ? Array.from({ length: 20_000 }, (_, index) => ({ ...first, name: `v${String(index)}` })) : [],
  );
  await change<SourceView>(page, "source/*", (source) => ({
    ...source,
    text: `${source.text}${"\n".repeat(lines)}`,
    code: Array.from({ length: lines }, (_, index) => index + 1),
  }));
  await openCrash(page, await serve("demo"));
  const list = region(page, "Variables in find()");
  await expect(list.getByText("v3", { exact: true })).toBeVisible();
  expect(await page.locator("li").count()).toBeLessThan(200);
  const blocked = await page.evaluate(async () => {
    let longest = 0;
    let last = performance.now();
    for (let count = 0; count < 30; count += 1) {
      if (count % 10 === 0) document.dispatchEvent(new KeyboardEvent("keydown", { key: "," }));
      await new Promise((resolve) => setTimeout(resolve, 50));
      longest = Math.max(longest, performance.now() - last);
      last = performance.now();
    }
    return longest;
  });
  expect(blocked).toBeLessThan(1500);
  await list.evaluate((element) => {
    element.scrollTop = element.scrollHeight;
  });
  await expect(list.getByText("v19999", { exact: true })).toBeVisible();
});

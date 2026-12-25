import type { Page, Request } from "@playwright/test";
import { expect, openCrash, test, tick, title } from "./hindsight.ts";

const faulty = "Line 48 in add() wrote n->next, 140,104,270 ticks earlier";

/** The button in the list of variables. The list of jumps has buttons with the same name. */
const ask = (page: Page, label: string) =>
  page.getByRole("region", { name: "value", exact: true }).getByRole("button", { name: `Who wrote ${label}?`, exact: true }).first();

test("the way from the crash to the faulty line, by mouse", async ({ page, serve }) => {
  await openCrash(page, await serve("demo"));
  await ask(page, "n").click();
  await expect(title(page)).toHaveText("Line 38 in find() wrote n, 7 ticks earlier");
  await expect(tick(page)).toHaveValue("831,209,164");
  await ask(page, "n").click();
  await expect(title(page)).toHaveText("Line 38 in find() wrote n, 15 ticks earlier");
  await ask(page, "n->next").click();
  await expect(title(page)).toHaveText(faulty);

  const answer = page.getByRole("region", { name: "value", exact: true });
  await expect(answer).toContainText("0x00089340");
  await expect(answer).toContainText("0x00089300");
  await expect(page.getByText("n->word[len] = '\\0';")).toBeVisible();

  await page.getByRole("button", { name: "Back one jump" }).click();
  await expect(tick(page)).toHaveValue("831,209,149");
  await page.getByRole("button", { name: "Back to the crash" }).click();
  await expect(title(page)).toHaveText(/^Trap in find/);
});

test("the way from the crash to the faulty line, by keyboard", async ({ page, serve }) => {
  await page.goto(await serve("demo"));
  // Inside of the source both the text and its host have the focus.
  const focused = page.locator(":focus").last();
  const tabTo = async (name: string) => {
    for (let count = 0; count < 60; count += 1) {
      await page.keyboard.press("Tab");
      const label = await focused.evaluate((element) => element.getAttribute("aria-label") ?? element.textContent);
      if (label === name) return;
    }
    throw new Error(`there is no way to ${name}`);
  };
  await expect(title(page)).toHaveText("The program trapped in find(), line 36");
  await tabTo("Go to the crash");
  await page.keyboard.press("Enter");
  await expect(title(page)).toHaveText(/^Trap in find/);
  await page.keyboard.press("w");
  await expect(title(page)).toHaveText("Line 38 in find() wrote n, 7 ticks earlier");
  await page.keyboard.press("w");
  await expect(title(page)).toHaveText("Line 38 in find() wrote n, 15 ticks earlier");
  await tabTo("n->next");
  await page.keyboard.press("Enter");
  await page.keyboard.press("w");
  await expect(title(page)).toHaveText(faulty);
  await page.keyboard.press("Alt+ArrowLeft");
  await expect(tick(page)).toHaveValue("831,209,149");
  await page.keyboard.press("Alt+ArrowRight");
  await expect(title(page)).toHaveText(faulty);
  await page.keyboard.press("Escape");
  await expect(title(page)).toHaveText(/^Trap in find/);
});

test("steps go in both directions", async ({ page, serve }) => {
  await openCrash(page, await serve("demo"));
  await page.getByRole("button", { name: "One tick back" }).click();
  await expect(tick(page)).toHaveValue("831,209,170");
  await page.keyboard.press(".");
  await expect(tick(page)).toHaveValue("831,209,171");
  // The crash is in the middle of its line, so the first step leads to the beginning.
  await page.getByRole("button", { name: "Line back" }).click();
  await expect(title(page)).toHaveText(/^find\(\), line 36/);
  await page.keyboard.press("Shift+F10");
  await expect(title(page)).toHaveText(/^find\(\), line 35/);
  await page.keyboard.press("F10");
  await expect(title(page)).toHaveText(/line 36/);
  await page.keyboard.press("Control+Shift+F11");
  await expect(title(page)).toHaveText(/^count_word\(\), line 58/);
  await page.keyboard.press("F11");
  await expect(title(page)).toHaveText(/^find\(\)/);

  await tick(page).fill("5,000,000");
  await page.keyboard.press("Enter");
  await expect(title(page)).toHaveText(/after opening vol1.txt$/);
  await tick(page).fill("900000000");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Enter a tick from 0 to 831,209,171.")).toBeVisible();
});

test("breakpoints stop a run in both directions and are remembered", async ({ page, serve }) => {
  await openCrash(page, await serve("demo"));
  await page.keyboard.press("Shift+F5");
  await expect(page.getByText("No breakpoints are set. This is the start of the recording.")).toBeVisible();
  await page.keyboard.press("End");

  // The lines of the source are behind the numbers, so a line is found by its text.
  await page.locator(".cm-gutterElement", { hasText: /^48$/ }).click();
  await expect(page.locator(".cm-gutterElement.breakpoint")).toHaveText("48");
  await page.getByRole("button", { name: "Run back" }).click();
  await expect(title(page)).toHaveText(/^add\(\), line 48/);
  const found = await tick(page).inputValue();
  await page.keyboard.press("Shift+F5");
  await expect(title(page)).toHaveText(/^add\(\), line 48/);
  await expect(tick(page)).not.toHaveValue(found);
  await page.getByRole("button", { name: "Run", exact: true }).click();
  await expect(tick(page)).toHaveValue(found);

  await page.reload();
  await page.getByRole("button", { name: "Go to the crash" }).click();
  await expect(page.locator(".cm-gutterElement.breakpoint")).toHaveText("48");

  // By keyboard: the text cursor begins in the current line.
  await page.getByRole("textbox", { name: "Source, wordcount.c" }).focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("F9");
  await expect(page.locator(".cm-gutterElement.breakpoint")).toHaveText(["37", "48"]);
  await expect(page.getByText("Breakpoint set at line 37")).toBeAttached();
  await page.keyboard.press("F9");
  await expect(page.locator(".cm-gutterElement.breakpoint")).toHaveText("48");
});

test("a query can be cancelled and asked again", async ({ page, serve }) => {
  await openCrash(page, await serve("demo"));
  await ask(page, "n").click();
  await expect(title(page)).toHaveText("Line 38 in find() wrote n, 7 ticks earlier");
  await ask(page, "n->next").click();
  await expect(page.getByText("Query running.").first()).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByText(/^Query cancelled/)).toBeVisible();
  await expect(tick(page)).toHaveValue("831,209,164");
  await page.getByRole("button", { name: "Ask again" }).click();
  await expect(title(page)).toHaveText(/^Line 47 in add\(\) wrote n->next/);
});

test("the memory answers who wrote its bytes", async ({ page, serve }) => {
  await openCrash(page, await serve("demo"));
  await page.keyboard.press("m");
  await page.getByRole("textbox", { name: "Address" }).fill("0x10b778");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "4 bytes at 0x0010b778" })).toBeVisible();
  await page.getByRole("button", { name: "Who wrote these bytes?" }).click();
  await expect(title(page)).toHaveText(/^Line 48 in add\(\) wrote 0x0010b778/);
});

test("dragging never piles up requests and ends at the last place", async ({ page, serve }) => {
  await openCrash(page, await serve("demo"));
  await page.waitForLoadState("networkidle");
  let running = 0;
  let most = 0;
  const isState = (url: string) => url.includes("/api/state");
  page.on("request", (request) => {
    if (isState(request.url())) most = Math.max(most, (running += 1));
  });
  const over = (request: Request) => {
    if (isState(request.url())) running -= 1;
  };
  page.on("requestfinished", over);
  page.on("requestfailed", over);
  // Slow answers, so that requests would pile up if they did not wait.
  await page.route("**/api/state*", async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 50));
    // The page can have given up the request meanwhile.
    await route.continue().catch(() => undefined);
  });
  const slider = page.getByRole("slider", { name: "Position in the recording" });
  const box = await slider.boundingBox();
  if (!box) throw new Error("the timeline is not visible");
  await page.mouse.move(box.x + box.width - 10, box.y + 40);
  await page.mouse.down();
  const way = box.width / 2 - 10;
  for (const part of [1, 2, 3, 4, 5, 6]) {
    await page.mouse.move(box.x + box.width - 10 - (way * part) / 6, box.y + 40, { steps: 10 });
    // In a short rest the lanes begin to ask for the ticks around.
    await page.waitForTimeout(150);
  }
  await page.mouse.up();
  await expect(title(page)).toHaveText(/after opening vol4.txt$/);
  await page.waitForLoadState("networkidle");
  // One for the position, and one of the lanes that is being given up.
  expect(most).toBeLessThanOrEqual(2);
});

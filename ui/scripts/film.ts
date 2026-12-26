// Takes the pictures of the film in the README, from the crash of the example
// to the faulty line: node ui/scripts/film.ts <recording> <folder with sources> <output>
// The output has numbered pictures and `film.json` with the time of each one.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { chromium, type Locator } from "@playwright/test";

const [recording, sources, output] = process.argv.slice(2);
if (!recording || !sources || !output) throw new Error("usage: film.ts <recording> <folder with sources> <output>");
const file = process.platform === "win32" ? "hindsight.exe" : "hindsight";
const executable = join(import.meta.dirname, "../../target/release", file);
const server = spawn(executable, ["serve", recording, "--source", sources], {
  stdio: ["ignore", "pipe", "ignore"],
  windowsHide: true,
});
const browser = await chromium.launch();
const frames: { file: string; time: number }[] = [];
mkdirSync(output, { recursive: true });
try {
  const [address] = (await once(createInterface(server.stdout), "line")) as [string];
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, locale: "en-US" });
  const show = async (time: number) => {
    const name = `${String(frames.length).padStart(3, "0")}.png`;
    await page.screenshot({ path: join(output, name) });
    frames.push({ file: name, time });
  };
  let [x, y] = [720, 600];
  /** The browser has no pointer in its pictures, so the page gets one. */
  const point = async () => {
    await page.mouse.move(x, y);
    await page.evaluate(
      ([left, top]) => {
        let pointer = document.getElementById("film-pointer");
        if (!pointer) {
          pointer = document.createElement("div");
          pointer.id = "film-pointer";
          pointer.innerHTML =
            '<svg width="22" height="28" viewBox="0 0 22 28"><path d="M2 2v20l5-5 4 9 4-2-4-8h7z" fill="#fff" stroke="#000" stroke-width="1.5"/></svg>';
          Object.assign(pointer.style, { position: "fixed", zIndex: "9999", pointerEvents: "none" });
          document.documentElement.append(pointer);
        }
        Object.assign(pointer.style, { left: `${String(left)}px`, top: `${String(top)}px` });
      },
      [x, y] as const,
    );
  };
  const move = async (target: Locator) => {
    await target.scrollIntoViewIfNeeded();
    const box = await target.boundingBox();
    if (!box) throw new Error("the target is not visible");
    const [fromX, fromY] = [x, y];
    const [toX, toY] = [box.x + box.width / 2, box.y + box.height / 2];
    const steps = 9;
    for (let step = 1; step <= steps; step += 1) {
      const way = 0.5 - 0.5 * Math.cos((Math.PI * step) / steps);
      [x, y] = [fromX + (toX - fromX) * way, fromY + (toY - fromY) * way];
      await point();
      await show(50);
    }
    await show(450);
  };
  const title = page.getByRole("heading", { level: 1 });
  const click = async (target: Locator, expected: string, time: number) => {
    await move(target);
    await page.mouse.click(x, y);
    await title.filter({ hasText: expected }).waitFor();
    await page.waitForLoadState("networkidle");
    // The panels arrive after the title.
    await page.waitForTimeout(400);
    await point();
    await show(time);
  };
  const ask = (label: string) =>
    page
      .getByRole("region", { name: "value", exact: true })
      .getByRole("button", { name: `Who wrote ${label}?`, exact: true })
      .first();

  await page.goto(address);
  await page.waitForLoadState("networkidle");
  await point();
  await show(2500);
  await click(page.getByRole("button", { name: "Go to the crash" }), "Trap in find()", 2800);
  await click(ask("n"), "7 ticks earlier", 2200);
  await click(ask("n"), "15 ticks earlier", 1800);
  await click(ask("n->next"), "Line 48 in add()", 6000);
  writeFileSync(join(output, "film.json"), JSON.stringify(frames));
} finally {
  await browser.close();
  server.kill();
}

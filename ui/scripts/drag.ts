// Measures the frames while the timeline of a recording is dragged for ten
// seconds: node ui/scripts/drag.ts <recording> <folder with sources>
import { spawn } from "node:child_process";
import { once } from "node:events";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { chromium } from "@playwright/test";

const [recording, sources] = process.argv.slice(2);
if (!recording || !sources) throw new Error("usage: drag.ts <recording> <folder with sources>");
const file = process.platform === "win32" ? "hindsight.exe" : "hindsight";
const executable = join(import.meta.dirname, "../../target/release", file);
const server = spawn(executable, ["serve", recording, "--source", sources], {
  stdio: ["ignore", "pipe", "ignore"],
  windowsHide: true,
});
const browser = await chromium.launch();
try {
  const [address] = (await once(createInterface(server.stdout), "line")) as [string];
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  let states = 0;
  page.on("response", (response) => {
    if (response.url().includes("/api/state") && response.ok()) states += 1;
  });
  await page.goto(address);
  await page.locator(".button-main").click();
  const box = await page.getByRole("slider").boundingBox();
  if (!box) throw new Error("the timeline is not visible");
  const y = box.y + box.height / 2;
  const at = (part: number) => box.x + box.width * (0.5 + 0.45 * Math.sin(part * 40));
  await page.waitForTimeout(3000);
  await page.mouse.move(at(0), y);
  await page.mouse.down();
  states = 0;
  const recorded = await page.evaluateHandle(() => {
    const frames: number[] = [];
    let last = performance.now();
    const next = (now: number) => {
      frames.push(now - last);
      last = now;
      requestAnimationFrame(next);
    };
    requestAnimationFrame(next);
    return frames;
  });
  const start = Date.now();
  while (Date.now() - start < 10_000) await page.mouse.move(at((Date.now() - start) / 10_000), y);
  const frames = (await recorded.jsonValue()).sort((a, b) => a - b);
  const seen = states;
  await page.mouse.up();
  const part = (share: number) => (frames[Math.floor((frames.length - 1) * share)] ?? NaN).toFixed(1);
  const seconds = frames.reduce((sum, frame) => sum + frame, 0) / 1000;
  console.log(`${(frames.length / seconds).toFixed(1)} frames per second, ${String(seen)} states shown`);
  console.log(`time of a frame: median ${part(0.5)} ms, p95 ${part(0.95)} ms, p99 ${part(0.99)} ms, longest ${part(1)} ms`);
} finally {
  await browser.close();
  server.kill();
}

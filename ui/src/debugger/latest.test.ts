import { expect, it } from "vitest";
import { Latest } from "./latest.ts";

it("works on one value at a time and skips to the latest one", async () => {
  const started: number[] = [];
  const finish: (() => void)[] = [];
  const latest = new Latest<number>((value) => {
    started.push(value);
    return new Promise((resolve) => finish.push(resolve));
  });
  for (const value of [1, 2, 3, 4]) latest.push(value);
  expect(started).toEqual([1]);
  finish[0]?.();
  await Promise.resolve();
  await Promise.resolve();
  expect(started).toEqual([1, 4]);
  finish[1]?.();
  await Promise.resolve();
  await Promise.resolve();
  latest.push(5);
  expect(started).toEqual([1, 4, 5]);
});

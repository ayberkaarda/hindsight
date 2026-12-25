import { describe, expect, it } from "vitest";
import { fileName, hex, letters, littleEndian, parseAddress, parseBytes, parseTick } from "./format.ts";

describe("ticks", () => {
  it.each([
    ["1,904,226", 1904226],
    ["1.904.226", 1904226],
    [" 12 ", 12],
    ["9e9", null],
    ["", null],
    ["-1", null],
    ["2000001", null],
  ])("reads %s", (text, tick) => {
    expect(parseTick(text, 2_000_000)).toBe(tick);
  });
});

describe("addresses", () => {
  it.each([
    ["0x80900", 0x80900],
    ["80900", 0x80900],
    ["0X10", 16],
    ["0x", null],
    ["100000", null],
    ["12 34", null],
  ])("reads %s", (text, address) => {
    expect(parseAddress(text, 0x100000)).toBe(address);
  });

  it("have eight digits", () => {
    expect(hex(0x80910)).toBe("0x00080910");
  });
});

it("reads bytes", () => {
  const bytes = parseBytes("68657200");
  expect(bytes).toEqual([0x68, 0x65, 0x72, 0]);
  expect(letters(bytes)).toBe("her·");
  expect(littleEndian(bytes)).toBe(0x726568n);
});

it("shortens a path", () => {
  expect(fileName("/a/b/c.rs")).toBe("c.rs");
  expect(fileName("a\\c.rs")).toBe("c.rs");
});

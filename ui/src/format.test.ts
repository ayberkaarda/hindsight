import { describe, expect, it } from "vitest";
import { argument, fileName, hex, letters, littleEndian, parseAddress, parseBytes, parseTick, readable } from "./format.ts";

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

it("writes a path as a part of a command", () => {
  expect(argument("target/çöküş-1.hsr")).toBe("target/çöküş-1.hsr");
  expect(argument("C:\\runs\\a.hsr")).toBe("C:\\runs\\a.hsr");
  expect(argument("my run (1).hsr")).toBe('"my run (1).hsr"');
  expect(argument("$(x).hsr")).toBe("'$(x).hsr'");
});

it("shortens a path", () => {
  expect(fileName("/a/b/c.rs")).toBe("c.rs");
  expect(fileName("a\\c.rs")).toBe("c.rs");
});

it("shows marks that turn the text around", () => {
  expect(readable("a\u202eb\u2066c\u200fd\n")).toBe("a\ufffdb\ufffdc\ufffdd\ufffd");
  expect(fileName("x/\u202ec.txt")).toBe("\ufffdc.txt");
  expect(readable("ışığı → 0x10")).toBe("ışığı → 0x10");
});

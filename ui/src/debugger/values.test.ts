import { describe, expect, it } from "vitest";
import type { FormView } from "../bindings/FormView.ts";
import type { ValueView } from "../bindings/ValueView.ts";
import type { VariableView } from "../bindings/VariableView.ts";
import { choose, compare, decode, findRow, formatOf, rowsOf } from "./values.ts";

const value = (text: string, parts: ValueView["parts"] = [], form: FormView = "signed"): ValueView => ({
  text,
  form,
  missing: null,
  parts,
});
const variable = (name: string, view: ValueView, more: Partial<VariableView> = {}): VariableView => ({
  name,
  ty: "int",
  parameter: false,
  hidden: false,
  value: view,
  doubt: null,
  subject: { kind: "variable", frame: 0, path: name },
  place: null,
  ...more,
});
const node = value('0x89310 -> {word: "bot", next: 0x0}', [
  { name: "word", subject: { kind: "variable", frame: 0, path: "n->word" }, value: value('"bot"') },
  { name: "next", subject: null, value: value("0x0", [], "pointer") },
], "pointer");

describe("the list of variables", () => {
  it("has the parts of a pointer below it, and parameters at the end", () => {
    const rows = rowsOf([variable("len", value("5"), { parameter: true }), variable("n", node, { ty: "Node *" })]);
    expect(rows.map(({ label, head, depth }) => [label, head, depth])).toEqual([
      ["n", "0x00089310", 0],
      ["n->word", '"bot"', 1],
      ["n->next", "0x00000000", 1],
      ["len", "5", 0],
    ]);
    expect(rows[0]?.target).toBe('{word: "bot", next: 0x0}');
  });

  it("folds what the user closed and what is long", () => {
    expect(rowsOf([variable("n", node)], { n: false })).toHaveLength(1);
    const items = Array.from({ length: 9 }, (_, index) => ({ name: String(index), subject: null, value: value("0") }));
    const list = [variable("list", value("[0, 0]", items))];
    expect(rowsOf(list)).toHaveLength(1);
    expect(rowsOf(list, { list: true })[4]?.label).toBe("list[3]");
    expect(findRow(list, "list[3]")?.head).toBe("0");
  });

  it("does not take a part of a hidden variable for the visible one", () => {
    const part = (text: string, subject: VariableView["subject"]) => [{ name: "x", subject, value: value(text) }];
    const list = [
      variable("a", value("{x: 1}", part("1", null), "other"), { hidden: true, subject: null }),
      variable("a", value("{x: 9}", part("9", { kind: "variable", frame: 0, path: "a.x" }), "other")),
    ];
    const rows = rowsOf(list);
    expect(rows.map(({ label, hidden }) => [label, hidden])).toEqual([
      ["a", true],
      ["a.x", true],
      ["a", false],
      ["a.x", false],
    ]);
    expect(choose(rows, "a.x", null)).toMatchObject({ head: "9", subject: { path: "a.x" } });
    expect(findRow(list, "a.x")?.head).toBe("9");
  });

  it("finds the target of any pointer, however deep it is", () => {
    const path = (path: string) => ({ kind: "variable", frame: 0, path }) as const;
    const pointer = (to: string, parts: ValueView["parts"]) => value(`0x100 -> ${to}`, parts, "pointer");
    const target = (label: string, text: string) => [{ name: "*", subject: path(label), value: value(text) }];
    const inner = [{ name: "p", subject: path("s.in.p"), value: pointer("7", target("*s.in.p", "7")) }];
    const items = [{ name: "0", subject: path("n->arr[0]"), value: pointer("8", target("*n->arr[0]", "8")) }];
    const list = [
      variable("s", value("{in: ...}", [{ name: "in", subject: path("s.in"), value: value("{p: 0x100}", inner, "other") }], "other")),
      variable("n", pointer("{arr: ...}", [{ name: "arr", subject: path("n->arr"), value: value("[0x100]", items, "other") }])),
      variable("pp", pointer("0x200", [{ name: "*", subject: path("*pp"), value: pointer("9", target("**pp", "9")) }])),
    ];
    for (const [label, head] of [["*s.in.p", "7"], ["*n->arr[0]", "8"], ["**pp", "9"], ["n->arr[0]", "0x00000100"]] as const) {
      expect(findRow(list, label)?.head, label).toBe(head);
    }
    expect(findRow(list, "*s.in.q")).toBeNull();
  });

  it("reads the letters in an address outside of the memory", () => {
    const [row] = rowsOf([variable("n", value("0x63746f62 -> <outside of the memory>"))]);
    expect(row).toMatchObject({ head: "0x63746f62", outside: true, text: "botc", target: null });
  });

  it("shows locals without debug information as in the bytecode", () => {
    const rows = rowsOf([
      variable("0", value("-1"), { ty: "i32", parameter: true, subject: { kind: "local", frame: 0, index: 0 } }),
      variable("1", value("1.5"), { ty: "f64", subject: { kind: "local", frame: 0, index: 1 } }),
    ]);
    expect(rows.map(({ label, head, target }) => [label, head, target])).toEqual([
      ["s0", "0xffffffff", "-1"],
      ["s1", "1.5", null],
    ]);
  });

  it("shows marks that turn the text around", () => {
    const [row] = rowsOf([variable("a\u202eb", value('"\u2066"'), { ty: "x\u200f" })]);
    expect(row).toMatchObject({ label: "a\ufffdb", head: '"\ufffd"', ty: "x\ufffd" });
  });

  it("begins with the pointer that a trap used", () => {
    const rows = rowsOf([variable("i", value("1")), variable("n", value("0x63746f62 -> <outside of the memory>"))]);
    expect(choose(rows, null, 0x63746f62)?.label).toBe("n");
    expect(choose(rows, null, null)?.label).toBe("i");
    expect(choose(rows, "gone", null)?.label).toBe("i");
  });
});

describe("bytes as a value", () => {
  it("has the form that the server names", () => {
    expect(formatOf("pointer", 4)).toBe("pointer");
    expect(formatOf("unsigned", 4)).toBe("unsigned");
    expect(formatOf("letter", 1)).toBe("unsigned");
    expect(formatOf("signed", 4)).toBe("signed");
    expect(formatOf("signedLetter", 1)).toBe("signed");
    expect(formatOf("float", 4)).toBe("bytes");
    expect(formatOf("signed", 16)).toBe("bytes");
  });

  it("knows the form of a part, whatever its type is called", () => {
    const part = { name: "small", subject: null, value: value("7", [], "signed") };
    const rows = rowsOf([variable("s", value("{small: 7}", [part], "other"), { ty: "struct s" })]);
    expect(rows.map(({ form }) => form)).toEqual(["other", "signed"]);
  });

  it("is little-endian", () => {
    expect(decode([0x10, 0x93, 0x08, 0], "pointer")).toBe("0x00089310");
    expect(decode([0xff, 0xff, 0xff, 0xff], "signed")).toBe("-1");
    expect(decode([0xff, 0xff, 0xff, 0xff], "unsigned")).toBe("4294967295");
    expect(decode([1, 0xab], "bytes")).toBe("01 ab");
  });

  it("marks the bytes that changed", () => {
    expect(compare("0x00089318", "0x00089300")).toEqual([
      { text: "0x000893", changed: false },
      { text: "00", changed: true },
    ]);
    expect(compare("9", "10")).toEqual([{ text: "10", changed: false }]);
    expect(compare("01 02", "01 03").at(-1)).toEqual({ text: "03", changed: true });
  });
});

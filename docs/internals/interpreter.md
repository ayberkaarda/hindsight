# The interpreter

`hs-vm` runs a WebAssembly module in two steps. `Module::new` validates the file and lowers every function to internal instructions. `Machine::run` executes them up to a given tick.

## Instructions

An internal instruction has 12 bytes: the operation, three slot numbers `d`, `a`, `b` and a 32-bit immediate value. A slot is an untyped 64-bit value in the frame of the function. The parameters and locals come first, the operand stack follows. Because WebAssembly is validated, the depth of the operand stack is known at every instruction, so each operand has a fixed slot.

The lowering saves instructions in three ways:

- `local.get` and constants write nothing. The instruction that uses the value reads the local directly or carries the constant. Before a local changes, and at the start of a block, waiting values are written to their slots. A write to a local always has an instruction, also `local.set 0 (local.get 0)`, because a search must find it.
- A comparison right before a conditional branch becomes part of the branch.
- An operation with a small constant has a form with an immediate value.

```text
br_if $done (i32.eqz (local.get $n))                          br 5 if not s0
local.set $sum (i32.add (local.get $sum) (local.get $n))      s1 = i32.add s1, s0
local.set $n (i32.sub (local.get $n) (i32.const 1))           s0 = i32.sub s0, 1
br $next                                                      br 1
```

The files in `crates/hs-vm/tests/snapshots` show the result for more functions. `cargo run -p hs-vm --example list MODULE` prints it for any module. Every instruction keeps the offset of the WebAssembly instruction it came from.

## Ticks

Each internal instruction is one tick ([ADR 0002](../adr/0002-instruction-count-as-clock.md)). A change of the lowering therefore changes the ticks, and the snapshots make such a change visible in a review.

- An instruction that traps does not count, and it changes nothing. A bulk operation checks its whole range first.
- A call of a function outside the machine stops it with `Exit::Host`. The call counts when its results are handed back.
- `enter` is the first instruction of every function. It checks the stack limits and sets the locals to zero.

## Calls

The arguments of a call are already in the operand slots of the caller. The frame of the called function starts there, so nothing is copied, and the results end up in the same place.

A slot number has 16 bits, and the stack has 65,536 slots behind its limit. `enter` is the only place that checks the limit; every later access of the frame is inside the stack. There is no `unsafe` code in the machine.

## Determinism

- WebAssembly leaves the bits of a computed NaN open. Here every computed NaN is the canonical one: `0x7fc00000` or `0x7ff8000000000000`.
- Limits of memory, tables, stack and call depth are fixed numbers. They count all instances together and do not depend on the computer. A memory never has more than 65,536 pages, and a store has at most 1,000 instances and 1,000 tables, so every state can be read from a file again.
- Time, random numbers and files do not exist inside the machine.

## Hostile modules

A module can come from anywhere, so loading and running must not panic or use memory without a bound.

- A file of a few bytes can declare 50,000 locals. They are stored as runs of one type, so a loaded module stays proportional to its file.
- References that come from outside the machine, as arguments or results, are checked against the existing functions.
- The time to load grows linearly with the file. The factor can be high: a branch table whose targets carry 1,000 values each takes several seconds for each megabyte.

## Tests

| Test | What it shows |
|---|---|
| [Official suite](../testsuite.md) | The supported features follow the specification. |
| `just diff 600` | Random programs give the same results, traps, globals and memory as Wasmtime. Running in steps of a few ticks gives the same as running at once. |
| `fuzz/` | Any file as a module, and the comparison above guided by coverage. Runs in CI on Linux. |
| `tests/lowering.rs`, `tests/machine.rs`, `tests/nan.rs` | Ticks, limits, traps and NaN bits, which the official suite does not test. |

Most functions made by `wasm-smith` trap after a few instructions. `crates/hs-diff/src/program.rs` therefore writes programs that keep addresses, divisors and loops in bounds most of the time and run for thousands of instructions. A test checks that the two generators together produce every internal instruction.

The comparison found one error that all other tests had missed. After a square root, the optimised build kept a NaN with other bits: the compiler had removed the `is_nan` test in front of the canonical value. The check now looks at the bits as an integer.

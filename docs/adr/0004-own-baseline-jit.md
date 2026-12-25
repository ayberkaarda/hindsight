# 0004: An own baseline compiler instead of Cranelift

Status: accepted, 2026-12-25

## Context

Interpreting is too slow to reach any moment of a long recording within a tenth of a second. Compiled code must agree with the interpreter on results, traps, ticks and memory at every segment border.

## Decision

A single-pass compiler turns the internal instructions of one function into x86-64 code, using `iced-x86` as the assembler. The interpreter stays the reference and executes the last instructions before a target, as well as everything that needs a hook on each instruction. Compiled code has no behaviour of its own for failures and rare instructions: it stops in front of them, and the interpreter executes them. [How the compiler works](../internals/compiler.md).

## Alternatives

- Cranelift: better code, but its optimiser moves and removes the writes and values that we must be able to observe. It would also be a large dependency for a tool whose machinery should be readable.

## Consequences

- Calls and returns are slower than they could be, because a saved state must be able to continue in the middle of them ([benchmarks](../benchmarks.md)).
- One processor architecture. On others the interpreter does all the work, slower but with the same results.
- `unsafe` code exists in this crate only. Every block states why it is sound.

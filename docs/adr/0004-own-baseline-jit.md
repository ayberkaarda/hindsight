# 0004: An own baseline compiler instead of Cranelift

Status: accepted, 2026-12-25

## Context

Interpreting is too slow to reach any moment of a long recording within a tenth of a second. Compiled code must agree with the interpreter on results, traps, ticks and memory at every segment border.

## Decision

A single-pass compiler turns the internal instructions of one function into x86-64 code, using `iced-x86` as the assembler. The interpreter stays the reference and executes the last instructions before a target, as well as everything that needs a hook on each instruction.

## Alternatives

- Cranelift: better code, but its optimiser moves and removes the writes and values that we must be able to observe. It would also be a large dependency for a tool whose machinery should be readable.

## Consequences

- One processor architecture. On others the interpreter does all the work, slower but with the same results.
- `unsafe` code exists in this crate and in one memory module only. Every block states why it is sound.

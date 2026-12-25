# 0001: An own virtual machine instead of a patched Wasmtime

Status: accepted, 2026-12-25

## Context

Time travel needs four things from the engine: an exact count of executed instructions, a stop at any count, a full copy of the state at that point, and a hook on every write. An optimising engine keeps values in machine registers and moves or removes writes, so each of these works against its design.

## Decision

We write a virtual machine whose state is plain data: value slots, frames, globals, tables and memory pages. `wasmparser` decodes and validates modules, because validation is not the subject of this project.

## Alternatives

- Patching Wasmtime: much faster code, but a fork of a large and fast-moving code base. Its own record and replay is in development; release 52.0.0 calls the work "not complete yet".
- Building on `wasmi`: its instruction set and state are private and change between versions, while our file format has to stay stable.

## Consequences

- We are slower than Wasmtime. The ratio is measured and published.
- Correctness is our own duty. The official test suite and differential fuzzing against Wasmtime are the evidence.

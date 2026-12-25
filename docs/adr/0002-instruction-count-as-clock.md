# 0002: The instruction count is the clock

Status: accepted, 2026-12-25

## Context

"The same moment" must mean the same thing while recording, while replaying, on both operating systems and in both engines.

## Decision

A tick is one executed internal instruction, counted in a `u64`. There is no other notion of time. The time of day exists only as a recorded result of a host function.

State at tick `t` means: `t` instructions have finished and the next one has not started. A trapping instruction does not finish, so the crash is at the tick before it takes effect.

## Alternatives

- Wall-clock time: not repeatable.
- Counting branches as `rr` does on real hardware: necessary there because the hardware counter is imprecise. We control the engine and can count exactly.

## Consequences

- The lowering from WebAssembly to internal instructions defines the clock. A change to it changes the ticks of old recordings, so the file header stores an engine version and other versions are refused.
- The JIT may add ticks in blocks, but it must report the exact tick when an instruction inside the block traps.

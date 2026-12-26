# Benchmarks

One computer: AMD Ryzen 5 7600, 32 GB, Windows 11. Measured on 2026-12-25 with a release build and no other work running. Each number is one program on one computer; read the ratios, not the milliseconds. Two runs differed by up to a third for our engine; wasmi once needed twice as long for `matrices`.

## Speed of execution

```sh
just guests
cargo run --release -p hs-diff --bin speed -- kernels
```

The programs are in `guests/rust/src/bin/kernels.rs`. All engines get the same WebAssembly file. Compile time is included for our engine only, where it is part of the run; Wasmtime compiles before the clock starts.

| Program | Million instructions | wasmi, ms | Interpreter, ms | Compiled, ms | Wasmtime, ms | Compiled is faster by | Interpreter to wasmi | Compiled to Wasmtime | Cost of tracking pages |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| sieve | 1091 | 563 | 1896 | 218 | 91 | 8.7× | 3.37× | 2.4× | 10 % |
| planets | 746 | 959 | 1662 | 232 | 50 | 7.2× | 1.73× | 4.6× | 8 % |
| matrices | 982 | 1180 | 1798 | 216 | 63 | 8.3× | 1.52× | 3.4× | -2 % |
| calls | 213 | 369 | 498 | 166 | 98 | 3.0× | 1.35× | 1.7× | 3 % |
| words | 915 | 1096 | 2083 | 319 | 109 | 6.5× | 1.90× | 2.9× | 3 % |
| sort | 1468 | 1384 | 3083 | 419 | 145 | 7.4× | 2.23× | 2.9× | 14 % |

| Goal | Result |
|---|---|
| Compiled code at least 5 times as fast as the interpreter | Reached by five of six programs, 6.5× as the geometric mean. **Missed by `calls` with 3.0×.** |
| Interpreter within 3 times of wasmi | Reached by five of six. **Missed by `sieve` with 3.4×.** |

What this does not show:

- `calls` does almost nothing but short calls. A return jumps through a table instead of using the return instruction of the processor, so the processor often predicts the target wrongly. That is the price for entering any saved state directly.
- Wasmtime is 2 to 5 times as fast. It has an optimiser, and it does not count instructions, stop at any of them, or note written pages.
- Tracking pages costs 14 % at most here. The differences between two runs are nearly as large, which is why one value is negative.
- A program that mostly uses instructions without compiled code gains nothing. In a loop around overlapping copies of 16 bytes, stopping each time makes the engine three times as slow as the interpreter alone.

## Recording, seeking and searching

A recording of 5.08 billion instructions. The method and more distances are in [time travel](internals/time-travel.md).

| Goal | Result |
|---|---|
| Recording takes at most 1.5 times as long as running | 1.31× |
| Seek anywhere, 95th percentile at most 100 ms | 76 ms |
| Last write to 8 bytes, 95th percentile at most 1 s | 687 ms |

## Size of the file

Each program of the speed table was recorded for one to one and a half minutes, on 2026-12-26 and with other programs running, so the time and with it the size of a minute is less exact than the size of the file.

```sh
hindsight record guests/rust/target/wasm32-wasip1/release/kernels.wasm sieve 12600
```

| Program | Rounds | Seconds | Billion instructions | File, MB | MB in a minute |
|---|---:|---:|---:|---:|---:|
| sieve | 12600 | 99.6 | 344 | 384 | 231 |
| planets | 2550 | 92.8 | 190 | 9.6 | 6 |
| matrices | 25000 | 60.3 | 307 | 27.9 | 28 |
| calls | 78000 | 65.0 | 110 | 2.5 | 2 |
| words | 14400 | 55.8 | 219 | 220 | 236 |
| sort | 5400 | 104.1 | 198 | 6357 | 3664 |

**The goal of at most 100 MB for a minute was missed:** the median is 129 MB. The size follows from how much of the memory changes between two snapshots. `sort` fills its memory with new random numbers, which cannot be compressed. Higher levels of compression were tried on shorter runs. They saved at most 12 % for `sieve` and `words` and nothing for `sort`. Fewer snapshots would make the file smaller and miss the goal for the seek instead.

A long recording stays usable: in the one of `words`, showing the calls in the middle of 219 billion instructions took 0.4 s with the start of the program. Verifying all its 4,381 segments took 2 min 15 s.

## Interface

`node ui/scripts/drag.ts <recording> <sources>` drags the timeline for ten seconds in a headless browser and counts the frames. `events.c` asks for the time a million times.

| Recording | Frames per second | p99 of a frame | States shown per second |
|---|---|---|---|
| `events.c`, 607 million instructions, 1,000,002 host calls | 60.0 | 16.8 ms | 47 to 49 |
| `wordcount.c`, 831 million instructions | 60.1 | 16.8 ms | 61 |

The goal is 60 frames per second with one million host calls. The timeline is drawn once from a profile with a fixed number of parts, so the number of calls does not matter while dragging. The profile takes 0.8 s for `events.c` and 0.07 s for `wordcount.c`. The number of states depends on what else the computer does: with other programs using most of the processor it fell to between 4 and 38 in a second, still with 60 frames. A headless browser draws without a graphics card, so this says little about slow displays.

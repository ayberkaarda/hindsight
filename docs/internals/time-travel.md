# Time travel

A tick is the number of executed instructions. The state at tick `t` is the one after `t` instructions, and the instruction executed at tick `t` turns it into the state at `t + 1`. `hs-query` moves between states and searches for instructions.

## Seek

`Timeline::seek` starts from the nearest known state before the target and runs forward. Known states are the snapshots in the file and a few states that the timeline keeps in memory, 512 MB at most:

- the state of each snapshot that was loaded,
- one state every 134 million ticks on the way,
- one state a million ticks before the target.

The last one makes steps backwards short: one step back is a seek to `t - 1`.

A snapshot depends on up to 32 earlier ones. They are read, checked and expanded on up to eight threads, large ones in several parts, and then used from the last one back, so each page is written once.

## Search

A search has a condition: a write to a range of bytes, to a global or to a local, a position in the code, or a depth of calls. It takes the segments one after the other, away from the start of the search.

1. For bytes, the index of the file tells which pages of 4 KiB were written in a segment. Segments that did not touch the range are skipped.
2. Every other segment is replayed from the snapshot before it, up to four at the same time. A probe sees each instruction before it is executed. Going back, the last match of a segment counts; going forward, the first one ends the replay.
3. The match in the nearest segment is the answer. If a segment has none, the search goes on.

| Question | Condition |
|---|---|
| Last write to bytes, a global, a local | the write itself |
| Reverse continue | position in the code |
| Back to the caller | fewer calls than now |
| One step back over a call | at most as many calls as now |

A write counts even if the value stays the same, also when a local is set to itself. Bytes written by a host function belong to the instruction that called it. The parameters of a function are written by its call, and its first instruction sets the other locals to zero, so every value of a local has an origin.

The probe is a type parameter of the interpreter. Without a probe the compiler removes it.

The index of a recording is trusted here. `hindsight replay --verify` compares it with a complete run; do that first with a file from someone else.

## Correctness

`crates/hs-query/tests/queries.rs` compares both directions of every condition with a slow answer on random programs. The programs call themselves, grow their memory, and end by returning, by a trap, by an exit, or in the middle of a cut file. The slow way knows nothing about instructions. Before each step it fills the memory, the globals and the locals with patterns, executes one instruction, and looks for what does not hold its pattern any more. It does this with three patterns, so it also finds a write that keeps the old value.

## Measurements

One computer, one program: `guests/rust` `sort` with 4,700,000 numbers, 5.08 billion instructions. The program moves random data, which cannot be compressed, so it is a hard case for the file size. 60 random questions for each row; times are 95th percentiles.

```sh
cargo run --release -p hs-query --example measure -- guests/rust/target/wasm32-wasip1/release/sort.wasm 4700000
```

| Million ticks between snapshots | File | Recording | Seek anywhere | Seek 20 million further | One step back | Last write to 8 bytes |
|---|---|---|---|---|---|---|
| 50 to 200 | 1113 MB | 1.40× | 72 ms | 24 ms | 12 ms | 336 ms |
| 50 to 400 (default) | 814 MB | 1.31× | 76 ms | 25 ms | 12 ms | 687 ms |
| 100 to 800 | 492 MB | 1.32× | 161 ms | 27 ms | 14 ms | 1280 ms |

"Recording" compares with running the same program without a recording. The time of a search includes all segments it had to replay.

Before there was compiled code, the default needed 246 ms for a seek. Compiled code alone brought it to 132 ms, because loading a snapshot took most of the rest. Snapshots are now cut into frames that are compressed and expanded on several threads. That also made recording cheaper: 1.31 instead of about 4 to 6 times the time of the compiled program.

The searches use the interpreter, because a probe looks at each instruction.

# The recording file, version 1

A `.hsr` file holds everything that is needed to replay one run of a program: the module, how it was started, the results of all calls that left the machine, and snapshots of its state.

**A recording contains what the program read**: input, files, arguments and the environment variables that were passed to it. Treat it like that data.

All numbers outside of the encoded parts are little-endian.

## Layout

```text
offset  size  content
0       8     89 48 53 52 0D 0A 1A 0A  ("\x89HSR\r\n\x1a\n")
8       4     format version, 1
12      4     engine version
16            chunks: META, MODL, then EVNT SNAP SEGM for each segment, then DONE
```

The engine version changes when the lowering of WebAssembly or the saved state changes, because a tick would then mean another moment. A file with another format or engine version is refused and never changed.

Every chunk has the same frame:

```text
0       4     kind
4       8     length of the content
12      16    first half of blake3(kind, content)
28            content
```

| Kind | Content |
|---|---|
| `META` | postcard: program name, arguments, environment, directory names, limits |
| `MODL` | zstd: the module file |
| `EVNT` | zstd: one postcard value for each event of the segment |
| `SNAP` | zstd frames: length of the state and of the page list (8 bytes each), state, page list; then the pages |
| `SEGM` | postcard: start and end tick, number of events, size of the memories, written pages, whether the snapshot is complete, state hash |
| `DONE` | postcard: how the program ended |

The types are in `crates/hs-record/src/model.rs` and `crates/hs-vm/src/state.rs`; postcard writes their fields in order.

## Segments

A segment is the run between two snapshots. An event belongs to the segment in which its call happens; it stores the tick, the import, the results and every byte the call wrote into the memory.

`SEGM` comes last, so a segment without it is not complete. A reader checks all checksums when it opens the file and stops at the first damaged chunk. Everything before stays usable, and the reader says where the file is damaged.

`written` lists the pages of 4 KiB that were written in the segment. A search for the last write to an address skips every segment that did not touch its page.

## Snapshots

The state in a snapshot is the one without memory: positions, frames, the used part of the stack, globals, tables and dropped segments. Then follow pages of 4 KiB:

- in a normal snapshot, the pages whose bytes changed since the snapshot before;
- in a complete snapshot, all pages that are not zero.

A state is built from the last complete snapshot, or from the start of the program, and all snapshots after it. A new complete snapshot is written when the changes since the last one hold as many pages as it would, and after 32 changes at the latest. So the file is at most about twice as large as with changes only.

The content of `SNAP` is one stream that is cut into independent frames, so that several threads can compress and expand it. The first frame ends before the pages, each other one holds 1,024 pages, the last one fewer. A reader accepts every cut between two pages.

The first snapshot comes after at least 50 million ticks, the next ones after 50 to 400 million, later if more pages were written. The end of the run always has a snapshot.

## State hash

The hash is blake3 in key derivation mode with the context `hindsight 2026-12-25 machine state` over:

1. the length of the encoded state (8 bytes) and the encoded state without memory,
2. the blake3 hash of each page of each memory, in order.

It is the same on every computer. `hindsight replay --verify` runs the program again and compares the hash, the written pages and the snapshot at the end of every segment.

## What a checksum does not prove

Checksums find damage. They do not prove who made a file. A reader must expect a file with correct checksums and hostile content: sizes are limited before memory is used, and every position in a saved state is checked before the machine continues from it. A module has at most 128 MiB, the events of a segment 80 MiB, and at most 32 snapshots follow each other without a complete one. A call has at most 1,000 results and 1,048,576 separate writes, and a program as many arguments, variables or directories.

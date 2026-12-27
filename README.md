<div align="center">

# Hindsight

**A time-travel debugger for WebAssembly programs. Record a program once, then move through its run in both directions and ask of any value: who wrote this?**

English | [Türkçe](README.tr.md)

[![CI](https://github.com/ayberkaarda/hindsight/actions/workflows/ci.yml/badge.svg)](https://github.com/ayberkaarda/hindsight/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ayberkaarda/hindsight)](https://github.com/ayberkaarda/hindsight/releases/latest)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

<img src="docs/images/en/03-answer.png" alt="Hindsight 140 million instructions before a crash: line 48 in add() is marked as the line that wrote n->next, the pointer is shown before and after the write, and signal lanes compare the write with the moment that read it" width="900">

</div>

A program that counts words has crashed. The pointer `n` holds letters instead of an address. Three times *Who wrote this?* leads to the line above, which wrote one byte too many, 140 million instructions before the crash. The last question took 0.3 seconds.

**Worth a look:**

- **An own virtual machine and compiler.** An interpreter and a compiler for x86-64, both written here, run WebAssembly 2.0 without SIMD. Both count every instruction the same way, so any moment has a number and both can stop at it ([interpreter](docs/internals/interpreter.md), [compiler](docs/internals/compiler.md)).
- **Replay is exact, and that is checked.** Every segment of a recording ends with a hash of the whole state. In CI, recordings made on Windows are replayed on Linux and the other way round, with both engines ([the file](docs/format/hsr.md)).
- **No answer is a guess.** Tests compare every kind of search with a slow method that tries each instruction. A variable whose value the debug information does not vouch for is marked ([time travel](docs/internals/time-travel.md), [source level](docs/internals/source-level.md)).
- **Compared with others, losses included.** The engine passes every test of the official WebAssembly suite within its features. Random programs are compared with Wasmtime, in CI too. Two of the speed goals and the one for the file size were missed for some programs, and [the table](#benchmarks) says so.
- **Recordings are treated as hostile.** Damaged files, modules and debug information are fuzzed. `unsafe` code exists only where compiled code is entered. Source files are read only below folders you name.

## Demo

<img src="docs/images/demo.gif" alt="Recording: a program crashed on a damaged pointer. Three questions, each a click on a variable, lead from the crash to line 48, which wrote one byte too many 140 million instructions earlier" width="900">

Taken from the real interface with the real engine behind it, in a headless browser. The pointer of the mouse is drawn in, and the pictures stay longer than the answers took.

## Features

- **Recording.** Files, time, random numbers, arguments and everything else that comes from outside is written down once, with snapshots of the changed memory pages. Recording costs 1.31 times the running time.
- **Any moment.** Drag the timeline or type a tick: 76 ms at the 95th percentile in a recording of 5 billion instructions.
- **Who wrote this?** For a variable, a part of it such as `list[2].name`, a local of the module or plain bytes. Every answer can be asked again, and the way back is kept.
- **Steps and breakpoints in both directions.** One tick, one source line, into, over or out of a function, or until a breakpoint.
- **Source level.** Lines, functions and typed variables of C and Rust programs from their DWARF information; bytecode where there is none.
- **Two engines that agree.** An interpreter and an x86-64 compiler with the same count of instructions. `--interpret` switches the compiler off.
- **Verification.** `replay --verify` runs a recording again and compares the hash of the state after every segment.
- **Three ways to use it.** A local web interface, the command line, and Visual Studio Code through the Debug Adapter Protocol.
- **English and Turkish**, both complete, usable with the keyboard, checked with axe in the browser tests.

Non-goals: a sandbox for hostile programs in production, threads, and debugging of native programs.

## Architecture

```mermaid
flowchart LR
  WASM["Program<br/>.wasm + DWARF"]
  subgraph Record["While the program runs"]
    VM["Virtual machine<br/>hs-vm + hs-jit"]
    WASI["WASI preview 1<br/>hs-wasi"]
  end
  HSR[("Recording<br/>.hsr")]
  subgraph Ask["Afterwards"]
    Q["Time travel and searches<br/>hs-query"]
    SYM["Lines and variables<br/>hs-symbols"]
    SES["What a debugger shows<br/>hs-session"]
  end
  CLI["Command line<br/>hs-cli"]
  UI["Web interface<br/>React + TypeScript"]
  ED["Visual Studio Code"]

  WASM --> VM
  WASI -- "events" --> VM
  VM -- "events, snapshots, hashes" --> HSR
  HSR --> Q --> SES
  WASM -.-> SYM --> SES
  Q -- "replays a segment" --> VM
  SES --> CLI
  SES -- "HTTP, 127.0.0.1" --> UI
  SES -- "DAP, stdio" --> ED
```

The three front ends only present answers of `hs-session`, so they cannot disagree. The machine has no input, output or clock of its own ([ADR-0001](docs/adr/0001-own-virtual-machine.md), [ADR-0002](docs/adr/0002-instruction-count-as-clock.md)).

**Critical path: who wrote these bytes?**

```mermaid
sequenceDiagram
  participant U as You
  participant Q as Search
  participant R as Recording
  participant V as Virtual machine
  U->>Q: who wrote n->next before tick 831,209,149?
  loop from the last segment to the first, until found
    Q->>R: were the pages of these bytes changed here?
    alt not changed
      R-->>Q: skip the segment
    else changed
      R->>V: load the snapshot, replay the segment
      V-->>Q: last store to these bytes, if any
    end
  end
  Q-->>U: tick 691,104,879, line 48, bytes before and after
```

Between two snapshots everything follows from the instructions, so a moment is reached by loading the snapshot before it and running forwards ([ADR-0003](docs/adr/0003-snapshots-and-replay.md), [time travel](docs/internals/time-travel.md)).

## Screenshots

All pictures show the example of the demo except where noted, taken by [`ui/scripts/pictures.ts`](ui/scripts/pictures.ts) from the real interface.

### What is in a recording

The first page says how the program ended, draws the whole run with every file it opened, and lists the private data in the file, so nobody shares it by accident.

![First page: the program trapped in find(), line 36, a timeline of 831 million instructions over seven files, and lists about the recording and its private data](docs/images/en/01-recording.png)

### The crash

The pointer `n` holds `0x63746f62`, the letters “botc”. The lanes show the line, the variable and every memory access of the last instructions, tick by tick.

![Trap in find(), line 36: source, call stack, variables and signal lanes for the last 13 instructions, with the bad pointer in red](docs/images/en/02-crash.png)

### Who wrote this?

Line 48 wrote a zero after the sixteenth letter of a word that has room for sixteen. The byte before and after, the jumps that led here and the 140,104,270 ticks between the write and its reader are all on one screen.

![Line 48 in add() wrote n->next: 0x00089340 became 0x00089300, with the four jumps from the crash listed on the left](docs/images/en/03-answer.png)

### Running backwards

A breakpoint on line 48, then *Run back*: the program stops at the last time this line began, not the next one.

![Stopped at add(), line 48, after running backwards from the crash, with a breakpoint marker in the margin](docs/images/en/04-breakpoint.png)

### Memory

Any bytes can be marked and asked about, also without a variable that belongs to them.

![Hex view of the memory at 0x0010b778 with four marked bytes and the button Who wrote these bytes?](docs/images/en/05-memory.png)

### Bytecode and machine code

The internal instructions with their distance in ticks, the x86-64 code that was made from them, the slots of the function, and the snapshots around this moment.

![Internals: segments with changed pages, bytecode of find(), the x86-64 code from the baseline compiler, slots and registers](docs/images/en/06-internals.png)

### Without debug information

A program built without `-g` can still be asked. Functions have numbers, and values are the slots of the machine.

![A stripped program: offset 0x0777 in function 18 wrote s0, 48 ticks earlier, with bytecode in place of source](docs/images/en/07-no-debug-information.png)

### A damaged file

A file that ends too early opens up to its last complete segment, and the page says what is missing.

![Damaged file: 11 complete segments could be opened, and the rest of the timeline is hatched as not in the file](docs/images/en/08-damaged.png)

### Narrow screens

The same page at the width of a phone, in a browser window of that size.

<img src="docs/images/en/09-phone.png" alt="The interface 390 pixels wide, with the answer above the timeline" width="300">

## Tech stack

| Component | Path | Stack |
|---|---|---|
| Virtual machine | [`crates/hs-vm`](crates/hs-vm) | Rust 2024, own interpreter for own register bytecode, `wasmparser` to validate |
| Compiler | [`crates/hs-jit`](crates/hs-jit) | Own baseline compiler to x86-64, `iced-x86` as the assembler |
| Recording | [`crates/hs-record`](crates/hs-record), [`crates/hs-wasi`](crates/hs-wasi) | Own file format with checked chunks, zstd, own WASI preview 1 |
| Searches and source level | [`crates/hs-query`](crates/hs-query), [`crates/hs-symbols`](crates/hs-symbols) | Own index over DWARF, read with `gimli` |
| Server | [`crates/hs-server`](crates/hs-server) | HTTP on the loopback address with the interface built in |
| Interface | [`ui`](ui) | React, TypeScript, Vite, CodeMirror; types generated from Rust with `ts-rs` |
| Editor | [`crates/hs-dap`](crates/hs-dap), [`editors/vscode`](editors/vscode) | Debug Adapter Protocol |
| Tests | | official WebAssembly suite, Wasmtime and wasmi as references, `cargo-fuzz`, Vitest, Playwright, axe |

## Quick start

**Try it with the example.**

1. Download the archive for Windows or Linux from the [latest release](https://github.com/ayberkaarda/hindsight/releases/latest) and unpack it. The programs are not signed, so Windows can show a warning. The Linux one needs glibc 2.39 or newer (Ubuntu 24.04).
2. In its folder, record the example, which crashes, and open the recording. The commands are the same in PowerShell and on Linux; the older Windows command prompt needs `hindsight` without `./`.

```sh
./hindsight record example/ledger.wasm
./hindsight serve ledger.hsr --source example
```

3. Open the printed address in a browser and go to the crash. `account->next` is no address any more. Open `account` under *Variables* and ask who wrote `next`. The answer is line 19, which copies a label without looking at its size.

The same on the command line:

```console
$ ./hindsight state ledger.hsr --variables
#0   largest_gap  ledger.c:38  0x502  s8 = i64.load [s8 + 16]
       account: struct account * = 0x11080 -> {label: "travel expen", next: 0x21736573 -> <outside of the memory>, ...
$ ./hindsight find ledger.hsr --variable "account->next"
tick 1082
set_label  ledger.c:19  0x5bf  i32.store8 [s6 + 0], s5
```

### Your own program

Programs are WebAssembly files for WASI preview 1, compiled with debug information: `cargo build --target wasm32-wasip1` for Rust, `clang --target=wasm32-wasip1 -g` of the [WASI SDK](https://github.com/WebAssembly/wasi-sdk) for C. From here on, `hindsight` is on the path.

```sh
hindsight record --dir ./data::/data --env MODE=test program.wasm argument
hindsight serve program.hsr --source ./src
```

A program sees only the directories given with `--dir` and the variables given with `--env`. The server listens only on this computer, and its address contains a secret. In the interface, drag the timeline, step in both directions, set breakpoints and look at the memory or the compiled code; <kbd>?</kbd> shows all keys. It speaks English and Turkish.

**A recording contains everything the program read**, also secrets. Look at it like that before you share it. The first page of the interface lists what is inside.

**This is a debugger, not a sandbox** for hostile programs in production.

### Command line

```sh
hindsight info program.hsr
hindsight replay --verify program.hsr                 # runs it again and compares every segment
hindsight state program.hsr --at 1200 --variables     # functions, lines and variables
hindsight state program.hsr --at 1200 --locals        # parameters and locals of the module
hindsight memory program.hsr 0x100 16 --at 1200       # bytes
hindsight find program.hsr --variable "list[2].name"  # last write to a variable or a part of it
hindsight find program.hsr --memory 0x100:4           # last write to these bytes
hindsight find program.hsr --line main.c:40           # last time a line began
hindsight find program.hsr --step --before 1200       # one source line back
hindsight find program.hsr --function parse --before 1200
hindsight find program.hsr --caller --before 1200
```

A moment is the number of executed instructions. `--after` searches forwards.

### Visual Studio Code

Install `hindsight-vscode-*.vsix` from the release with *Extensions: Install from VSIX*. *Step Back* and *Reverse* go into the past, and *Break on Value Change* finds the last write. [Setup](editors/vscode/README.md). `hindsight dap` speaks the Debug Adapter Protocol for other editors; only Visual Studio Code is tested.

### Build it

You need Rust (`rust-toolchain.toml` chooses the version), Node.js 26.15.1, pnpm 12.30.1, [just](https://just.systems) and cargo-deny 0.22.3.

```sh
git clone https://github.com/ayberkaarda/hindsight.git
cd hindsight
just setup                         # install the interface packages
pnpm --dir ui build                # the interface is built into the program
cargo build --release -p hs-cli    # target/release/hindsight
just package                       # the archive and the extension
node scripts/demo.mjs              # the recording of the demo
```

## Benchmarks

AMD Ryzen 5 7600, 32 GB, Windows 11. Methods and all numbers are in [benchmarks](docs/benchmarks.md).

| Goal | Result | |
|---|---|---|
| Every test of the official suite within the supported features passes on both engines | 0 failed; [skipped ones with reasons](docs/testsuite.md) | reached |
| Interpreter at most 3 times as slow as wasmi | 1.4 to 3.4 times | missed by one of six programs |
| Compiled code at least 5 times as fast as the interpreter | 3.0 to 8.7 times, 6.5 on average | missed by one of six programs |
| Compared with Wasmtime | 1.7 to 4.6 times as slow | no goal |
| Recording takes at most 1.5 times as long | 1.31 times | reached |
| Go to any moment of 5 billion instructions, p95 at most 100 ms | 76 ms | reached |
| Find the last write there, p95 at most 1 s | 0.69 s | reached |
| At most 100 MB for each recorded minute, median of six programs | about 129 MB; from 2 MB to 3.7 GB | **missed** |
| Drag the timeline at 60 frames per second with a million host calls | 60, in a headless browser | reached |

## Running tests

```sh
just check      # everything below
just rust       # format, clippy, unit and property tests, the official WebAssembly suite
just ui         # type check, lint and unit tests of the interface
just e2e        # browser tests against the real executable, headless
just deny       # licences, advisories and sources of all packages
just diff 60    # random programs against Wasmtime for a minute
```

`just rust` downloads the official test suite and a C compiler on the first run.

## CI

- **c-programs:** compiles the C examples once for all other jobs.
- **rust:** on Windows and Linux: format, clippy with warnings as errors, all Rust tests; on Linux also steps backwards in a real Visual Studio Code on a virtual screen.
- **replay:** recordings made on Windows are verified on Linux and the other way round, with both engines.
- **interface:** on Windows and Linux: type check, lint, unit tests, and browser tests with accessibility checks.
- **supply-chain:** licences and advisories, secrets in the whole history, known vulnerabilities.
- **fuzz:** hostile modules, recordings and debug information, and random programs against Wasmtime; weekly and when the engine changes.
- **release:** builds the packages, unpacks them, finds the planted bug with them, and drafts a release for a version tag.

## Security notes

- **A recording contains everything the program read**, also secrets. The first page of the interface lists it.
- **Recordings, modules and debug information are hostile input.** Sizes and counts are limited, damaged files are reported, and all readers are fuzzed.
- **The server listens only on this computer**, and its address contains a secret token ([ADR-0005](docs/adr/0005-local-web-ui.md)).
- **Source files are read only below folders you name.** Paths inside a recording are never opened.
- **A recorded program sees only what you give it** with `--dir` and `--env`, and links in these directories are not followed.
- **`unsafe` is allowed only in the compiler**, where compiled code is entered.

## Project status

| Phase | Scope | Status |
|---|---|---|
| 0 | Workspace, CI, decisions | Done |
| 1 | Interpreter, official test suite | Done |
| 2 | Recording and exact replay | Done |
| 3 | Time travel and searches | Done |
| 4 | Source lines and variables | Done |
| 5 | Compiler for x86-64 | Done |
| 6 | Web interface and editor | Done |
| 7 | Packages, benchmarks, documentation | Done |

### Known limitations

- WebAssembly 2.0 without SIMD. No threads, garbage collection, exceptions, 64-bit memory or component model.
- WASI preview 1 without sockets. One program at a time, and no JavaScript host.
- Windows and Linux on x86-64.
- Programs that move much random data make large files: sorting random numbers without a pause wrote 3.7 GB in a minute.
- Debug information in separate files is not read. C++ is not tested.
- A new version can refuse recordings of an older one, because a change of the engine changes the count of instructions.
- Not tested: screen readers (there is an automatic accessibility check), browsers other than Chromium, a real phone.

## Project structure

```text
hindsight/
├── crates/
│   ├── hs-vm/        Virtual machine: validation, bytecode, interpreter
│   ├── hs-jit/       Compiler to x86-64
│   ├── hs-wasi/      Files, time and arguments for recorded programs
│   ├── hs-record/    The recording file, recording and replay
│   ├── hs-query/     Moving in time, searches
│   ├── hs-symbols/   Lines, functions and variables from DWARF
│   ├── hs-session/   Calls, variables, steps and questions for all front ends
│   ├── hs-server/    Local server with the interface built in
│   ├── hs-dap/       Debug adapter
│   ├── hs-cli/       The program `hindsight`
│   └── hs-diff/      Comparison with Wasmtime and wasmi
├── ui/                   Interface, browser tests, scripts for the pictures
├── editors/vscode/       Extension for Visual Studio Code
├── guests/               Example programs in Rust and C
├── fuzz/                 Fuzz targets
├── scripts/              Packages, notices, the demo
└── docs/                 Decisions, internals, file format, benchmarks
```

## Documentation

| Document | Contents |
|---|---|
| [Interpreter](docs/internals/interpreter.md), [compiler](docs/internals/compiler.md) | How a program runs and how instructions are counted |
| [Time travel](docs/internals/time-travel.md) | Seeking, searches and their speed |
| [Source level](docs/internals/source-level.md) | From DWARF to lines and variables |
| [Interface and editor](docs/internals/interface.md) | Server, timeline, debug adapter |
| [Recording file](docs/format/hsr.md) | The format `.hsr` byte by byte |
| [Benchmarks](docs/benchmarks.md), [official test suite](docs/testsuite.md), [versions](docs/versions.md) | Reports |
| [docs/adr/](docs/adr/) | Decisions: [0001](docs/adr/0001-own-virtual-machine.md) own virtual machine, [0002](docs/adr/0002-instruction-count-as-clock.md) instructions as the clock, [0003](docs/adr/0003-snapshots-and-replay.md) snapshots and replay, [0004](docs/adr/0004-own-baseline-jit.md) own compiler, [0005](docs/adr/0005-local-web-ui.md) local web interface |
| [docs/DECISIONS.md](docs/DECISIONS.md), [docs/BACKLOG.md](docs/BACKLOG.md) | Small decisions, and ideas outside the scope |

## Prior art

- [rr](https://rr-project.org/) made record and replay practical for native Linux programs, with reverse execution in gdb.
- [Wasmtime](https://github.com/bytecodealliance/wasmtime/blob/release-52.0.0/RELEASES.md) debugs guest programs with lldb today. Its record and replay "has started to land" and is "not complete yet", according to the notes of release 52.0.0 (December 2026).
- [Timecraft](https://github.com/dispatchrun/timecraft) recorded and replayed WebAssembly on Wazero. It was archived in February 2024.
- [Wasm-R3](https://github.com/sola-st/wasm-r3) records WebAssembly in web pages and turns the recordings into benchmarks.

## License

Apache-2.0, see [LICENSE](LICENSE). The archives contain a list of the software of other authors.

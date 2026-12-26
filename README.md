<div align="center">

# Hindsight

**A time-travel debugger for WebAssembly programs. Record a program once, then move through its run in both directions and ask of any value: who wrote this?**

English | [Türkçe](README.tr.md)

[![CI](https://github.com/ayberkaarda/hindsight/actions/workflows/ci.yml/badge.svg)](https://github.com/ayberkaarda/hindsight/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ayberkaarda/hindsight)](https://github.com/ayberkaarda/hindsight/releases/latest)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

<img src="docs/images/demo.gif" alt="A program crashed on a damaged pointer. Three questions, each a click on a variable, lead from the crash to line 48, which wrote one byte too many 140 million instructions earlier" width="900">

</div>

In the film a program that counts words has crashed. The pointer `n` holds letters instead of an address. Three times *Who wrote this?* leads to the line that wrote one byte too many, 140 million instructions before the crash. The last question took 0.3 seconds.

**Worth a look:**

- **An own virtual machine and compiler.** An interpreter and a compiler for x86-64, both written here, run WebAssembly 2.0 without SIMD. Both count every instruction the same way, so any moment has a number and both can stop at it ([interpreter](docs/internals/interpreter.md), [compiler](docs/internals/compiler.md)).
- **Replay is exact, and that is checked.** Every segment of a recording ends with a hash of the whole state. In CI, recordings made on Windows are replayed on Linux and the other way round, with both engines ([the file](docs/format/hsr.md)).
- **No answer is a guess.** Tests compare every kind of search with a slow method that tries each instruction. A variable whose value the debug information does not vouch for is marked ([time travel](docs/internals/time-travel.md), [source level](docs/internals/source-level.md)).
- **Compared with others, losses included.** The engine passes every test of the official WebAssembly suite within its features. Random programs are compared with Wasmtime, in CI too. Two of the speed goals and the one for the file size were missed for some programs, and [the table](#measured) says so.
- **Recordings are treated as hostile.** Damaged files, modules and debug information are fuzzed. `unsafe` code exists only where compiled code is entered. Source files are read only below folders you name.

## Try it

1. Download the archive for Windows or Linux from the [latest release](https://github.com/ayberkaarda/hindsight/releases/latest) and unpack it. The programs are not signed, so Windows can show a warning. The Linux one needs glibc 2.39 or newer (Ubuntu 24.04).
2. In its folder, record the example, which crashes, and open the recording. On Linux write `./hindsight`.

```sh
hindsight record example/ledger.wasm
hindsight serve ledger.hsr --source example
```

3. Open the printed address in a browser and go to the crash. `account->next` is no address any more. Open `account` under *Variables* and ask who wrote `next`. The answer is line 19, which copies a label without looking at its size.

The same on the command line:

```console
$ hindsight state ledger.hsr --variables
#0   largest_gap  ledger.c:38  0x502  s8 = i64.load [s8 + 16]
       account: struct account * = 0x11080 -> {label: "travel expen", next: 0x21736573 -> <outside of the memory>, ...
$ hindsight find ledger.hsr --variable "account->next"
tick 1082
set_label  ledger.c:19  0x5bf  i32.store8 [s6 + 0], s5
```

## Your own program

Programs are WebAssembly files for WASI preview 1, compiled with debug information: `cargo build --target wasm32-wasip1` for Rust, `clang --target=wasm32-wasip1 -g` of the [WASI SDK](https://github.com/WebAssembly/wasi-sdk) for C.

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

## How it works

While the program runs, Hindsight writes down what comes from outside, such as file contents and the time, and now and then a snapshot of the pages that have changed. Everything in between follows from the instructions. To reach a moment, it loads the snapshot before it and runs forwards. To find the last write, it replays segments from the end to the beginning and watches every store; segments that did not touch the page are skipped.

- Internals: [interpreter](docs/internals/interpreter.md), [compiler](docs/internals/compiler.md), [time travel](docs/internals/time-travel.md), [source level](docs/internals/source-level.md), [interface and editor](docs/internals/interface.md), [recording file](docs/format/hsr.md)
- Decisions: [with alternatives](docs/adr), [small ones](docs/DECISIONS.md)
- Reports: [benchmarks](docs/benchmarks.md), [official test suite](docs/testsuite.md), [versions](docs/versions.md)

## Measured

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

## Limits

- WebAssembly 2.0 without SIMD. No threads, garbage collection, exceptions, 64-bit memory or component model.
- WASI preview 1 without sockets. One program at a time, and no JavaScript host.
- Windows and Linux on x86-64.
- Programs that move much random data make large files: sorting random numbers without a pause wrote 3.7 GB in a minute.
- Debug information in separate files is not read. C++ is not tested.
- A new version can refuse recordings of an older one, because a change of the engine changes the count of instructions.
- Not tested: screen readers (there is an automatic accessibility check), browsers other than Chromium, a real phone.

## Build

You need Rust (`rust-toolchain.toml` chooses the version), Node.js 26.15.1, pnpm 12.30.1, [just](https://just.systems) and cargo-deny 0.22.3.

```sh
just setup
just check                         # everything CI runs
cargo build --release -p hs-cli    # target/release/hindsight
just package                       # the archive and the extension
node scripts/demo.mjs              # the recording of the film
```

## Prior art

- [rr](https://rr-project.org/) made record and replay practical for native Linux programs, with reverse execution in gdb.
- [Wasmtime](https://github.com/bytecodealliance/wasmtime/blob/release-52.0.0/RELEASES.md) debugs guest programs with lldb today. Its record and replay "has started to land" and is "not complete yet", according to the notes of release 52.0.0 (December 2026).
- [Timecraft](https://github.com/dispatchrun/timecraft) recorded and replayed WebAssembly on Wazero. It was archived in February 2024.
- [Wasm-R3](https://github.com/sola-st/wasm-r3) records WebAssembly in web pages and turns the recordings into benchmarks.

## Licence

[Apache-2.0](LICENSE). The archives contain a list of the software of other authors.

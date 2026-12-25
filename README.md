# Hindsight

A time-travel debugger for WebAssembly programs. Record a program once, then move through its execution in both directions and ask who last wrote a value.

**Status: under construction.** The virtual machine runs WebAssembly 2.0 programs without SIMD, counts every instruction and can stop at any of them. A run can be recorded and replayed bit for bit, on Windows and on Linux. Searches go backwards from any moment to the instruction that wrote a value. Source lines and the interface follow.

## Build

You need Rust (the version is chosen by `rust-toolchain.toml`), Node.js 26.15.1, pnpm 12.30.1 and [just](https://just.systems).

```sh
just setup
just check
cargo run -p hs-cli -- serve
```

## Record and replay

```sh
cargo run --release -p hs-cli -- record --dir ./data::/data program.wasm argument
cargo run --release -p hs-cli -- replay --verify program.hsr
cargo run --release -p hs-cli -- info program.hsr
```

Programs are WebAssembly files for WASI preview 1, for example from `cargo build --target wasm32-wasip1`. A program sees only the directories given with `--dir` and the variables given with `--env`.

## Go back in time

```sh
hindsight state program.hsr --at 1200 --locals        # functions, parameters and locals
hindsight memory program.hsr 0x100 16 --at 1200       # bytes
hindsight find program.hsr --memory 0x100:4           # last write to these bytes
hindsight find program.hsr --local 1 --before 1200    # last write to a local
hindsight find program.hsr --function parse --before 1200
hindsight find program.hsr --caller --before 1200
```

A moment is the number of executed instructions. `--after` searches forwards. [How it works and how fast it is](docs/internals/time-travel.md).

**A recording contains everything the program read**, also secrets. Look at it like that before you share it.

This is a debugger, not a sandbox for hostile programs in production.

## Documents

- [Decisions with alternatives](docs/adr)
- [Small decisions](docs/DECISIONS.md)
- [How the interpreter works](docs/internals/interpreter.md)
- [Time travel](docs/internals/time-travel.md)
- [The recording file](docs/format/hsr.md)
- [Results of the official WebAssembly test suite](docs/testsuite.md)
- [Version report](docs/versions.md)

## Prior art

- [rr](https://rr-project.org/) made record and replay practical for native Linux programs, with reverse execution in gdb.
- [Wasmtime](https://github.com/bytecodealliance/wasmtime/blob/release-52.0.0/RELEASES.md) debugs guest programs with lldb today. Its record and replay "has started to land" and is "not complete yet", according to the notes of release 52.0.0 (December 2026).
- [Timecraft](https://github.com/dispatchrun/timecraft) recorded and replayed WebAssembly on Wazero. It was archived in February 2024.
- [Wasm-R3](https://github.com/sola-st/wasm-r3) records WebAssembly in web pages and turns the recordings into benchmarks.

## Licence

[Apache-2.0](LICENSE)

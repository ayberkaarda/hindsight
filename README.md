# Hindsight

A time-travel debugger for WebAssembly programs. Record a program once, then move through its execution in both directions and ask who last wrote a value.

**Status: under construction.** The virtual machine runs WebAssembly 2.0 programs without SIMD, counts every instruction and can stop at any of them. Nothing can be recorded yet.

## Build

You need Rust (the version is chosen by `rust-toolchain.toml`), Node.js 26.15.1, pnpm 12.30.1 and [just](https://just.systems).

```sh
just setup
just check
cargo run -p hs-cli -- serve
```

## Documents

- [Decisions with alternatives](docs/adr)
- [Small decisions](docs/DECISIONS.md)
- [How the interpreter works](docs/internals/interpreter.md)
- [Results of the official WebAssembly test suite](docs/testsuite.md)
- [Version report](docs/versions.md)

## Prior art

- [rr](https://rr-project.org/) made record and replay practical for native Linux programs, with reverse execution in gdb.
- [Wasmtime](https://github.com/bytecodealliance/wasmtime/blob/release-52.0.0/RELEASES.md) debugs guest programs with lldb today. Its record and replay "has started to land" and is "not complete yet", according to the notes of release 52.0.0 (December 2026).
- [Timecraft](https://github.com/dispatchrun/timecraft) recorded and replayed WebAssembly on Wazero. It was archived in February 2024.
- [Wasm-R3](https://github.com/sola-st/wasm-r3) records WebAssembly in web pages and turns the recordings into benchmarks.

## Licence

[Apache-2.0](LICENSE)

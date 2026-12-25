# Version report

Checked on 2026-12-25. The complete Rust set, including the packages of later phases, was resolved together with Rust 1.100.1 without a conflict. The interface packages are locked in `ui/pnpm-lock.yaml`.

| Tool | Version | Use |
|---|---|---|
| Rust | 1.100.1 | installed through `rust-toolchain.toml` |
| Node.js | 26.15.1 | build time only |
| pnpm | 12.30.1 | build time only |
| just | 1.60.0 | command runner |
| cargo-deny | 0.22.3 | licences and advisories |
| Trivy, gitleaks | 0.77.0, 8.30.1 | CI only |

`wasmi` 2.0.6 brings `wasmparser` 0.228.0 next to our 0.264.0. It is a development dependency only; `just shipped` checks this.

## C compiler

`scripts/fetch-wasi-sdk.mjs` downloads wasi-sdk 35.0 and compares its SHA-256. It compiles `guests/c` and is not part of the product.

## Companions that were added

| Package | Version | Needed by |
|---|---|---|
| tower | 0.5 | tests of the server without a network port |
| wasm-encoder, wat, arbitrary | 0.264.0, 1.264.0, 1.5.0 | tests and random programs |
| rustc-demangle | 0.1.28 | readable names of Rust functions |
| cargo-fuzz | 0.13.2 with nightly-2026-09-12 | CI only |
| @eslint/js | 10.0.1 | eslint |
| @types/node, @types/react, @types/react-dom | see `ui/package.json` | type checking |
| @fontsource-variable/chivo, chivo-mono | 5.3.1 | the approved design |

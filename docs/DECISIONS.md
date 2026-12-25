# Decisions

Small decisions that are cheap to change. Larger ones are in [adr](adr).

| Date | Decision | Reason |
|---|---|---|
| 2026-12-25 | `getrandom` draws the start-up token. It was not in the original version table. | The standard library has no documented source of secret random bytes. |
| 2026-12-25 | A crate is added in the phase that fills it. | An empty crate shows a structure that does not exist yet. |
| 2026-12-25 | Chivo and Chivo Mono are bundled through `@fontsource-variable` 5.3.1 (OFL-1.1). | They are part of the approved design, and the interface may not load anything from outside. |
| 2026-12-25 | The official suite runs in version 2.0 and in version 3.0. | Many 3.0 files mix new features into every module, so 3.0 alone skips basic behaviour that 2.0 tests. |
| 2026-12-25 | Random programs come from `wasm-smith` and from an own generator. | `wasm-smith` covers the format, but its functions rarely run longer than twenty instructions. |
| 2026-12-25 | Every computed NaN is canonical. | The bits differ between processors, and a recording must replay on another computer. |
| 2026-12-25 | `hs-vm` is optimised in the development profile. | The official suite and the interpreter tests are too slow otherwise. Overflow checks stay on. |

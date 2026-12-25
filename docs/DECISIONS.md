# Decisions

Small decisions that are cheap to change. Larger ones are in [adr](adr).

| Date | Decision | Reason |
|---|---|---|
| 2026-12-25 | `getrandom` draws the start-up token. It was not in the original version table. | The standard library has no documented source of secret random bytes. |
| 2026-12-25 | A crate is added in the phase that fills it. | An empty crate shows a structure that does not exist yet. |
| 2026-12-25 | Chivo and Chivo Mono are bundled through `@fontsource-variable` 5.3.1 (OFL-1.1). | They are part of the approved design, and the interface may not load anything from outside. |

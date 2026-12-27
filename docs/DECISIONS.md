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
| 2026-12-25 | The reader checks the whole recording when it opens it. There is no separate table of contents. | One pass finds the segments and all damage. The planned file sizes are read in under a second. |
| 2026-12-25 | Links in the directories of a program are never followed. | The place of a path follows from its text, so nothing leads out of the directory. Programs that need links do not work. |
| 2026-12-25 | A program must have `_start`. Libraries cannot be recorded. | One way to start keeps the clock and the file simple. |
| 2026-12-25 | Tables, globals and the used stack are stored completely in each snapshot. | They are small in compiled programs; only memory needs tracking of changes. |
| 2026-12-25 | One read or write moves at most 16 MiB. | The recorder keeps every byte, and WASI allows shorter results. |
| 2026-12-25 | A recording is not written into a directory that the program may change. | The program could damage its own recording. |
| 2026-12-25 | Tables can have one million entries together, not ten. | A damaged file could otherwise ask for gigabytes. Compiled programs use a few thousand. |
| 2026-12-25 | A write counts even if the value stays the same. | The question is which instruction wrote the bytes, and a wrong value is often written twice. |
| 2026-12-25 | The call writes the parameters of a function, and its first instruction writes zero to the other locals. | So every local has an origin, and a search never leaves the call it belongs to. |
| 2026-12-25 | Snapshots stay 50 to 400 million instructions apart until the compiler exists. | Closer snapshots double the file. The compiler will shorten the way from a snapshot to the target instead. |
| 2026-12-25 | `find --offset` refuses an offset whose instruction became part of another one. | The next instruction can be in another branch, so taking it would be a guess. |
| 2026-12-25 | `hs-symbols` uses `gimli` with an own index instead of `addr2line`. | Variables need the entries of `gimli` in any case, and `addr2line` has no memory limit for damaged files. |
| 2026-12-25 | A value that may belong to another variable is shown with a mark, and searches refuse it. | A wrong origin costs more time than none. |
| 2026-12-25 | The C programs are compiled in one CI job and handed to the others. | The compiler is a download of several hundred megabytes. |
| 2026-12-25 | `memmap2` provides the memory for code, not `region`. | It has a safe interface that turns writable pages into executable ones. |
| 2026-12-25 | Snapshots stay 50 to 400 million instructions apart, now with the compiler. | All goals for time are reached. Twice the distance saves 40 % of the file but misses two of them. |
| 2026-12-25 | Large snapshots are cut into frames of 1,024 pages. | Frames are compressed and expanded on several threads, and older readers accept them. |
| 2026-12-25 | `--interpret` switches the compiler off. | If two engines ever disagree, a user can find out without a debugger. |
| 2026-12-26 | The interface talks plain HTTP, not WebSocket. | One request has one answer, and closing the connection cancels it. Progress is asked for with a second request. |
| 2026-12-26 | Source files are read only below folders that the user names, by the end of their path. | A recording from someone else names its own paths. Opening a network path would send the user's credentials there. |
| 2026-12-26 | Two threads each keep a position in the recording: one for the views, one for questions. | A long search does not stop the timeline. |
| 2026-12-26 | Ticks end at 2^53. | JavaScript can tell all of them apart. A run of that length would take months. |
| 2026-12-26 | A step into a function skips its opening line. | The function has not stored its parameters there, so they have no values yet. |
| 2026-12-26 | The editor extension takes the executable only from the settings of the user. | An opened folder could otherwise start any program. |
| 2026-12-26 | A source file is shown only for the name that has the most folders in common with it, and for none if two are equal. | Many projects have a `src/lib.rs`, and so has the standard library. |
| 2026-12-26 | The archives contain a small program that crashes, with its source. | Somebody without a compiler can find a bug backwards within a minute. |
| 2026-12-26 | The extension package is written by a script of this repository. | The usual tool brings more than a hundred packages for a zip file with two lists. |
| 2026-12-26 | The executables are not signed. | A certificate costs money each year. The release has checksums. |
| 2026-12-27 | A second thread for questions, without kept states, helps while the first one is busy. | A short question of another tab must not wait for a long one. Interrupting the long one would lose its work. |
| 2026-12-27 | A name that several statics have is refused outside of the function that declares one, and the answer lists the full names. | A `use` can choose any of them, and the debug information does not contain it. |
| 2026-12-27 | `--force` writes the new recording beside the old one and moves it at the end. | A recording that breaks must not destroy a good one. What it has so far stays in its own file and can be opened. |
| 2026-12-27 | One call fills at most 65,536 buffers, and a request for more than 64 MiB of random numbers fails. | A recording holds every write of a call. Shorter reads are allowed, but shorter random numbers are not. |

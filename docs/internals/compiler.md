# Compiler

The interpreter defines what a program does. `hs-jit` does the same faster: it turns the internal instructions of a function into x86-64 code. There is no optimiser. Each internal instruction becomes a few instructions of the processor, in the same order, so the result can be read next to its source. The files in `crates/hs-jit/tests/snapshots` show it for small functions.

## One place for everything unusual

Compiled code has a single way out: it stops *in front of* an instruction and returns to Rust, with the position and the clock. The interpreter then executes this instruction.

This is used for what is rare or complicated: growing the memory, writing to tables, calls out of the machine, copies that are long or overlap. A stop costs about as much as 30 to 100 interpreted instructions, so a loop that needs one in every round can be slower than in the interpreter. It is also used for every failure. Compiled code does not know what a division by zero means, only that it cannot do it. So the kinds of traps, their order and their exact tick are decided in one place, and a mistake in the compiler cannot invent another behaviour for them.

After a stop the interpreter runs until it reaches an instruction where compiled code can be entered.

## State

Every result is written to its slot in memory at once. A register only saves reading the slot again. So the state is complete at every instruction, and a stop has nothing to repair. At places that can be reached from elsewhere, the compiler forgets which slots are in registers.

Called functions do not use the stack of the processor. A call writes a frame to the same list that the interpreter uses, and jumps. A return reads the position from the list and jumps through a table that has one address for each internal instruction. That costs a little on each call, but a state from a recording can be entered directly, and a recursion of any depth cannot overflow a native stack.

A function is compiled when it is called for the first time. Until then its address in the table leads to a stop, so no compiled code has to be changed later.

## The clock

A block is a sequence of instructions that is only entered at its start. At the start, compiled code subtracts the number of its instructions from the number that is left until the limit. If too few are left, it stops, and the interpreter does the rest of the way to the exact tick. A stop in the middle of a block gives back what was not executed.

## Written pages

Each store marks its page of 4 KiB in a table, which is what snapshots and searches need. An access can touch two pages only if its address is not a multiple of its width; that case is out of the way. What this costs is measured in [benchmarks](../benchmarks.md).

## Safety

- `unsafe` code is in `enter.rs`, with the reason for each block: the call into the compiled code, and the length of the list of frames after it. The only other place is the call of that function in `engine.rs`.
- Memory with code is writable or executable, never both. Each function gets its own pages, so nothing changes while another thread uses the code.
- Every address in the memory of the program is checked. The checks for the stack and the depth of calls are the same as in the interpreter: `enter`, the first instruction of each function, looks at them.
- A state can come from a damaged file. Values in slots can then be anything, also in the upper half of a 32-bit slot, so addresses and indices use the lower half only.
- Functions with more than 200,000 internal instructions or 500,000 instructions of the processor, and new functions after 256 MiB of code, stay with the interpreter. So no file can keep the compiler busy for long.

This is not a sandbox for hostile programs. It has no protection against attacks through the timing of the processor.

## Requirements

An x86-64 processor with SSE4.1, POPCNT, LZCNT and BMI1, which means nearly every one since 2013. On others the interpreter does everything. `--interpret` asks for that; the recording is the same byte for byte.

## Tests

| Test | What it shows |
|---|---|
| [Official suite](../testsuite.md) | It runs with both engines. Every state in which a run stops, with the written pages, must be the same. |
| `just diff 600` | Random programs run four ways, interpreted and compiled, at once and in small steps, and in Wasmtime. Results, traps, ticks, states and memory must agree. |
| `crates/hs-jit/tests/engine.rs` | A run that is stopped at each of its ticks; copies and divisions at their borders; threads that compile the same functions; extreme functions. It also shows that functions are compiled at all, because the engine would silently use the interpreter otherwise. |
| `crates/hs-vm/tests/state.rs` | Changed states from a damaged file end the same way in both engines, also with impossible upper halves of slots. |
| `crates/hs-cli/tests/guests.rs` | Both engines write the same file for real programs. |

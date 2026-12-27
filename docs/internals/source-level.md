# Source level

Compilers describe their output in DWARF sections: which instruction belongs to which line, where each function begins, and where each variable is. `hs-symbols` reads these sections, `hs-query` connects them with a state of the program. A module without them can be used at the level of instructions.

DWARF counts addresses from the start of the code section. The interpreter keeps the offset of every internal instruction in the file, so the way from a position to a line is one subtraction and one search.

## Functions and lines

Compiled code contains functions that were inlined into others. Each of them is a frame of its own: `state` shows it with the line that is executed in it, and the function around it with the line of the call.

A step by lines goes to the nearest moment at which a line of the current function begins. Called functions are stepped over, also inlined ones. When the function is left on the way, the step goes on in its caller, so a step back from the first line of a function leads to the line of the call. The search has one condition for both cases: a line begins at this depth, or there are fewer calls than now.

Several instructions of a module can become one internal instruction. A line whose instructions have all become part of others is skipped.

## Variables

The place of a variable is a small program for a stack machine. The result is an address, a local or a global of the module, a constant, or several parts at different places. The type then tells how to read the bytes: numbers, characters, pointers, arrays, bit fields, structures, unions and enums. For Rust, the active variant of an enum is chosen by its tag. If the program stores none, it is the only variant that can exist; if several could, there is no value. Also for Rust, `&str`, `String`, slices and `Vec` are shown by their content.

All of this has limits for the depth, the number of items and the length of a text, because a damaged program can contain a list that never ends.

### Several statics with one name

In Rust each function can have its own `static CALLS`, and each module, too. A name means the static that is declared in the function itself. If there is none and several others have the name, the debug information does not tell which one a `use` has chosen, so the command lists them and asks for the name with its module, like `order::COUNT`. An answer always contains the full name if there are several.

### When there is no value, or a doubtful one

Without optimisation nearly every variable has a place on the stack in memory. With optimisation the information has gaps and mistakes. The debugger shows a value only with a reason, and says what is wrong otherwise:

| Shown | Reason |
|---|---|
| `<optimised out>` | The information names no place for this instruction. |
| `<on the operand stack>` | The value is in the middle of a computation and has no slot with a name. |
| `<not declared yet>` | C variables have a place in the whole block, also before their declaration. |
| `<the function has not stored it yet>` | The first instructions of the function have not set up its frame. |
| `(its place may hold something else by now)` | See below. |
| `(the compiler kept only this constant)` | One constant is given for the whole block. LLVM does this even for the first value of a counter. |
| `(it may have no value yet)` | Some way to this instruction does not write to the variable. |

Compilers give a local that is not needed any more to another variable. The information does not always end the first one, and a debugger that trusts it shows the value of a different variable. So for each local, `hs-query` follows all ways through the function from the start of the range in which the variable is valid to the current instruction. If a write to the local lies on some way, the value is marked. If it lies on every way and the variable is a parameter with a single place for the whole function, the parameter is gone.

The opposite question is whether a variable has a value yet. The line of the declaration is not enough: a declaration can cover several lines, and Rust allows the first value to come later. So the same search looks for a write to the bytes of the variable, or for the computation of its address, which is how a function that fills an array gets it. An array that is filled in a loop keeps the mark, because the search cannot know that the loop runs at least once.

## Who wrote this variable?

`find --variable account->next` follows the path to a place and searches for the last write to it, as described in [Time travel](time-travel.md). There are two rules on top:

- If it is not certain that the place belongs to the variable, there is no search.
- With optimisation a place belongs to a variable only for a part of the function. A search forward ends where the place is given to the next variable, also if that happens with the write that was found.
- A variable on the stack shares its memory with variables of earlier calls. A write counts only if the call of the function was not left in between. Otherwise the answer is that this call did not write the variable. A structure that was passed by value was written by the caller, so this rule does not apply to it.

A bit field shares its bytes with its neighbours, so a write to them is no proof. The command refuses and names the bytes for a search with `--memory`.

The path is followed at the moment of the question. If `account` itself changes later, the question is still about the account it pointed to.

## Correctness

- `guests/rust/src/bin/shapes.rs` and `guests/c/shapes.c` contain values of all supported kinds. Every variable at every stop is compared with a reviewed snapshot, without and with optimisation. A value that has no mark must also be the same at both levels; this comparison found the wrong constants described above.
- `corners.rs` and `corners.c` do the same for cases that are easily shown wrong: negative numbers in bit fields and tags, pointers with a length, names that hide each other, two files with one name, and variables that take turns in one place.
- Steps in both directions are compared with a walk through a list of all executed instructions.
- Debug information with random damage must lead to a value or an error, never to a crash, and memory for the index is limited to 1 GiB. Tables that many entries share are counted for each use, so a small file cannot make reading slow. One question visits at most ten million entries. A type that needs more has no value: with only a part of its fields the value could be wrong. The tests do this with some copies, and a fuzzer runs in CI.

## Limits

- DWARF in separate files is not read.
- Before version 4, DWARF does not say whether an expression gives the address of a variable or its value. So with `-gdwarf-2` or `-gdwarf-3` only variables with a place in the frame or at a fixed address have a value. These are most variables without optimisation and few with it. Lines and functions are complete.
- C++ is not tested. Its base classes are not shown.
- Values of `HashMap` and other collections besides `Vec` are shown as the structures they consist of.

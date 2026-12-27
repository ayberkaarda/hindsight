# The interface and the editor

`hs-session` answers everything that a debugger shows: calls, variables, steps, questions. The command line, the web interface and the debug adapter only present its answers, so they cannot disagree.

![The crash of the example: the timeline, the source line and the damaged pointer](../images/en/02-crash.png)

![An answer: the line that wrote the bytes, before and after the write](../images/en/03-answer.png)

## Server

`hindsight serve` opens the recording once. After that, nothing in it changes, and the requests need no order.

| Request | Answer |
|---|---|
| `GET /api/recording` | What does not depend on a tick. It waits until the file is open. |
| `GET /api/state`, `/variables`, `/memory`, `/internals` | The program at a tick |
| `GET /api/source/{file}` | The text of a source file and its lines with code |
| `GET /api/profile` | Depth of the calls and number of events for equally long parts of the run |
| `POST /api/jump` | The end of a step or a run, or the write that was asked for |
| `GET /api/progress/{id}` | How many segments a question has finished, or that it waits for others |

Every thread that works owns a position in the recording. One serves the views; its next tick is usually near the last one, so it answers in milliseconds. Another one answers questions, which can take seconds. While it is busy, a second one answers the short questions of other tabs. It keeps no states of earlier questions, and it exists only if the program has at most 200 MB of memory, because each question can replay four segments at once. If no thread is free, the question waits and the interface says so. When the browser closes a connection, the handler is dropped and sets a flag that all loops look at.

[ADR 0005](../adr/0005-local-web-ui.md) explains the token and the other checks.

## Profile

The timeline shows how many functions were being executed. The largest number in each part of the run must be exact, or a short and deep recursion would be invisible. Looking at every call would be slow, so the compiled code does no extra work: its limit for nested calls is set to the deepest call so far. Only a call that goes deeper stops the compiled code, and the interpreter executes it and raises the limit. The parts are measured on several threads, each from its nearest snapshot.

The lighter line is the average of eight samples in each part.

## Editor

`hindsight dap` speaks the Debug Adapter Protocol on its input and output. The session begins at the end of the recording. `stepBack` and `reverseContinue` go into the past. A data breakpoint is a question about the memory: a run backwards stops at the last write to it.

The protocol has no step backwards into a function. The web interface has one.

`editors/vscode` contains the small extension that starts the adapter. A test in CI starts the real editor and presses its buttons.

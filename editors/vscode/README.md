# Hindsight for Visual Studio Code

Opens a recording in the debugger of the editor. The session begins where the program ended. *Step Back* and *Reverse* go into the past.

1. Put the `hindsight` executable on the path, or name it in the setting `hindsight.executable`.
2. Record a program: `hindsight record program.wasm`
3. Add this to `.vscode/launch.json` and start it:

```json
{
  "type": "hindsight",
  "request": "launch",
  "name": "Open the recording",
  "recording": "${workspaceFolder}/program.hsr",
  "sources": ["${workspaceFolder}"]
}
```

`sources` names the folders with the source files of the program. Without it the folder of the workspace is used. Files anywhere else are never read.

To find out who wrote a value, right-click it under *Variables*, choose *Break on Value Change* and then *Reverse*.

`pnpm unit` runs the tests that need no editor. `pnpm install && pnpm test` starts the editor and steps through an example. That opens a window.

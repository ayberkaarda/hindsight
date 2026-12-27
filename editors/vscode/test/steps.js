// Runs inside the editor and uses its commands, as the buttons do.
const assert = require("node:assert");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const vscode = require("vscode");

const folder = vscode.workspace.workspaceFolders[0];
const file = join(folder.uri.fsPath, "ledger.c");
const source = readFileSync(file, "utf8").split("\n");
const line = (text) => source.findIndex((line) => line.includes(text)) + 1;

exports.run = async () => {
  let arrived = () => {};
  vscode.debug.registerDebugAdapterTrackerFactory("hindsight", {
    createDebugAdapterTracker: () => ({
      onDidSendMessage: (message) => message.event === "stopped" && arrived(message.body.reason),
    }),
  });
  /** Does something and waits until the program stops again. */
  const stop = async (action) => {
    const stopped = new Promise((resolve, reject) => {
      arrived = resolve;
      setTimeout(() => reject(new Error("the program did not stop")), 30_000).unref?.();
    });
    await action();
    const reason = await stopped;
    const session = vscode.debug.activeDebugSession;
    const { stackFrames } = await session.customRequest("stackTrace", { threadId: 1 });
    return [reason, stackFrames[0].name, stackFrames[0].line];
  };
  const press = (command) => () => vscode.commands.executeCommand(`workbench.action.debug.${command}`);

  const position = new vscode.Position(line('open_account("travel') - 1, 0);
  vscode.debug.addBreakpoints([new vscode.SourceBreakpoint(new vscode.Location(vscode.Uri.file(file), position))]);
  // Without sources the breakpoint is only found if the folder of the workspace is used.
  const configuration = {
    type: "hindsight",
    request: "launch",
    name: "test",
    recording: process.env.RECORDING,
  };
  const start = async () => assert(await vscode.debug.startDebugging(folder, configuration));
  assert.deepStrictEqual(await stop(start), ["exception", "largest_gap", line("llabs(")]);
  // The editor needs a moment to select the stopped function.
  await new Promise((resolve) => setTimeout(resolve, 1000));

  // The program failed in the middle of a line, so the first step leads to its beginning.
  for (const text of ["llabs(", "account = account->next)"]) {
    assert.deepStrictEqual(await stop(press("stepBack")), ["step", "largest_gap", line(text)]);
    await new Promise((resolve) => setTimeout(resolve, 1000));
  }
  const breakpoint = ["breakpoint", "main", position.line + 1];
  assert.deepStrictEqual(await stop(press("reverseContinue")), breakpoint);
  await vscode.debug.stopDebugging();
};

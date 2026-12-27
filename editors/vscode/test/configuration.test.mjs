// The parts of the extension that need no editor.
import assert from "node:assert";
import { readFileSync } from "node:fs";
import test from "node:test";

const registered = {};
const vscode = {
  debug: {
    registerDebugAdapterDescriptorFactory: () => ({}),
    registerDebugConfigurationProvider: (type, provider) => {
      registered[type] = provider;
      return {};
    },
  },
  workspace: { workspaceFolders: undefined },
};
// Only the editor has a module with this name.
const source = readFileSync(new URL("../extension.js", import.meta.url), "utf8");
const extension = {};
new Function("require", "exports", source)(() => vscode, extension);
extension.activate({ subscriptions: [] });

const folder = (fsPath) => ({ uri: { fsPath } });
const resolve = (folder, configuration) => registered.hindsight.resolveDebugConfiguration(folder, configuration);

test("without sources the folder of the workspace is used", () => {
  const open = { type: "hindsight", request: "launch", recording: "a.hsr" };
  assert.deepStrictEqual(resolve(folder("/one"), open), { ...open, sources: ["/one"] });
  assert.deepStrictEqual(resolve(undefined, open), { ...open, sources: [] });
  vscode.workspace.workspaceFolders = [folder("/one"), folder("/two")];
  assert.deepStrictEqual(resolve(undefined, open), { ...open, sources: ["/one", "/two"] });
});

test("sources of the user stay as they are", () => {
  for (const sources of [[], ["/src"]]) {
    const open = { request: "launch", sources };
    assert.deepStrictEqual(resolve(folder("/one"), open), open);
  }
});

test("a start without a configuration stays empty, so that the editor offers to write one", () => {
  assert.deepStrictEqual(resolve(folder("/one"), {}), {});
});

const vscode = require("vscode");

/** Starts the executable from the settings of the user. A workspace cannot choose another one. */
exports.activate = (context) => {
  const factory = {
    createDebugAdapterDescriptor() {
      const executable = vscode.workspace.getConfiguration("hindsight").get("executable");
      return new vscode.DebugAdapterExecutable(executable, ["dap"]);
    },
  };
  context.subscriptions.push(vscode.debug.registerDebugAdapterDescriptorFactory("hindsight", factory));
};

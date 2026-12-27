const vscode = require("vscode");

/** Starts the executable from the settings of the user. A workspace cannot choose another one. */
exports.activate = (context) => {
  const factory = {
    createDebugAdapterDescriptor() {
      const executable = vscode.workspace.getConfiguration("hindsight").get("executable");
      return new vscode.DebugAdapterExecutable(executable, ["dap"]);
    },
  };
  // The defaults in package.json only help while someone writes launch.json.
  const provider = {
    resolveDebugConfiguration(folder, configuration) {
      // Without any configuration the editor offers to write one.
      if (!configuration.request || configuration.sources) return configuration;
      const folders = folder ? [folder] : (vscode.workspace.workspaceFolders ?? []);
      return { ...configuration, sources: folders.map(({ uri }) => uri.fsPath) };
    },
  };
  context.subscriptions.push(
    vscode.debug.registerDebugAdapterDescriptorFactory("hindsight", factory),
    vscode.debug.registerDebugConfigurationProvider("hindsight", provider),
  );
};

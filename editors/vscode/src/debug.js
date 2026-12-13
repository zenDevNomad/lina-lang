"use strict";

// The "lina" debug type: VS Code starts `lina dap` (the CLI resolved as for
// "Run with sample data") and speaks the Debug Adapter Protocol with it.

const vscode = require("vscode");

function registerDebugging(context, resolveCli) {
  context.subscriptions.push(
    vscode.debug.registerDebugAdapterDescriptorFactory("lina", {
      createDebugAdapterDescriptor(session) {
        const folder = session.workspaceFolder ? session.workspaceFolder.uri.fsPath : undefined;
        const resolved = resolveCli(folder);
        if (resolved.error) {
          void vscode.window.showErrorMessage(resolved.error);
          return undefined;
        }
        return new vscode.DebugAdapterExecutable(resolved.path, ["dap"]);
      },
    }),
    // F5 on a script without a launch.json debugs the active file.
    vscode.debug.registerDebugConfigurationProvider("lina", {
      resolveDebugConfiguration(_folder, config) {
        if (!config.type && !config.request && !config.name) {
          const editor = vscode.window.activeTextEditor;
          if (editor && editor.document.languageId === "lina") {
            return {
              type: "lina",
              request: "launch",
              name: "Debug script",
              program: editor.document.uri.fsPath,
            };
          }
        }
        return config;
      },
    })
  );
}

module.exports = { registerDebugging };

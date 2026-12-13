const fs = require("fs");
const path = require("path");
const vscode = require("vscode");
const { LanguageClient, TransportKind } = require("vscode-languageclient/node");
const { resolveExecutable } = require("./lib/paths");
const { registerSampleRun } = require("./src/sampleRun");
const { registerDebugging } = require("./src/debug");

let client;
let outputChannel;

// Some installers drop the executable bit when unpacking the VSIX.
function restoreExecutableBit(bundled) {
  if (process.platform === "win32") {
    return;
  }
  try {
    if (fs.existsSync(bundled)) {
      fs.accessSync(bundled, fs.constants.X_OK);
    }
  } catch {
    try {
      fs.chmodSync(bundled, 0o755);
    } catch {
      // Reported as a missing executable.
    }
  }
}

function firstWorkspaceFolder() {
  const folders = vscode.workspace.workspaceFolders;
  return folders && folders.length > 0 ? folders[0].uri.fsPath : undefined;
}

// Resolves `lina` (the CLI) or `lina-lsp` (the server) to an absolute path;
// see lib/paths.js for the order. Relative settings resolve against
// `folder`, or the first workspace folder, never the process's directory.
function resolveBinary(context, kind, folder) {
  const config = vscode.workspace.getConfiguration("lina");
  const server = kind === "server";
  return resolveExecutable({
    base: server ? "lina-lsp" : "lina",
    setting: server ? "lina.serverPath" : "lina.cliPath",
    configured: config.get(server ? "serverPath" : "cliPath"),
    // Earlier versions defaulted to the bare command names; they mean "not set".
    defaultValues: [server ? "lina-lsp" : "lina"],
    extensionPath: context.extensionPath,
    autoDetect: config.get("autoDetectServerPath"),
    trusted: vscode.workspace.isTrusted,
    workspaceFolder: folder || firstWorkspaceFolder(),
    prepareBundled: restoreExecutableBit,
    missingHint: server
      ? "The Lina language server was not found. Install lina-lsp on PATH or set lina.serverPath to its absolute path."
      : "The lina command was not found. Install lina on PATH or set lina.cliPath to its absolute path.",
  });
}

function buildClient(context) {
  const resolved = resolveBinary(context, "server");
  if (resolved.error) {
    void vscode.window.showErrorMessage(resolved.error);
    outputChannel.appendLine(resolved.error);
    return undefined;
  }
  outputChannel.appendLine(`Starting ${resolved.path}`);

  const serverOptions = {
    command: resolved.path,
    transport: TransportKind.stdio,
    options: {
      env: process.env,
      // Never the workspace folder: the server must not pick up files
      // relative to an untrusted workspace.
      cwd: path.dirname(resolved.path),
    },
  };

  const clientOptions = {
    documentSelector: [
      { scheme: "file", language: "lina" },
      { scheme: "untitled", language: "lina" },
    ],
    outputChannel,
    synchronize: {
      fileEvents: vscode.workspace.createFileSystemWatcher("**/*.lina"),
    },
  };

  // The client reads its trace level from `<id>.trace.server`, so the id
  // must be `lina` for the contributed `lina.trace.server` setting to apply.
  return new LanguageClient(
    "lina",
    "Lina Language Server",
    serverOptions,
    clientOptions
  );
}

async function startClient(context) {
  client = buildClient(context);
  if (client) {
    await client.start();
  }
}

async function stopClient() {
  if (!client) {
    return;
  }
  const running = client;
  client = undefined;
  await running.stop();
}

async function restartClient(context) {
  await stopClient();
  await startClient(context);
}

function activate(context) {
  outputChannel = vscode.window.createOutputChannel("Lina Language Server");
  context.subscriptions.push(outputChannel);

  context.subscriptions.push(
    vscode.commands.registerCommand("lina.restartLanguageServer", async () => {
      await restartClient(context);
      if (client) {
        void vscode.window.showInformationMessage("Lina language server restarted.");
      }
    }),
    // A trusted workspace may resolve a relative lina.serverPath.
    vscode.workspace.onDidGrantWorkspaceTrust(() => restartClient(context))
  );

  const resolveCli = (folder) => resolveBinary(context, "cli", folder);
  registerSampleRun(context, resolveCli);
  registerDebugging(context, resolveCli);

  return startClient(context);
}

function deactivate() {
  return stopClient();
}

module.exports = {
  activate,
  deactivate,
};

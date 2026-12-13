// "Lina: Run with sample data": runs the current script with `lina run` and
// shows the output in a read-only editor beside it.

const { spawn } = require("child_process");
const fs = require("fs");
const path = require("path");
const vscode = require("vscode");
const {
  discoverSamples,
  extensionForMime,
  inputsFromFiles,
  isUsableChoice,
  languageForMime,
  outputMime,
  runArgs,
} = require("../lib/samples");

const SCHEME = "lina-output";
const STATE_PREFIX = "lina.sampleData:";
const LANGUAGES = new Set(["lina"]);

class OutputProvider {
  constructor() {
    this.contents = new Map();
    this.emitter = new vscode.EventEmitter();
    this.onDidChange = this.emitter.event;
  }

  provideTextDocumentContent(uri) {
    return this.contents.get(uri.toString()) ?? "";
  }

  set(uri, text) {
    this.contents.set(uri.toString(), text);
    this.emitter.fire(uri);
  }
}

function describeInputs(inputs) {
  return inputs.length === 0
    ? "no inputs"
    : inputs.map((input) => `${input.name}=${vscode.workspace.asRelativePath(input.file)}`).join(", ");
}

async function pickSampleData(document) {
  const scriptPath = document.uri.fsPath;
  const candidates = discoverSamples(scriptPath);
  const browse = { label: "$(folder-opened) Browse...", description: "Pick input files", browse: true };
  const none = { label: "$(circle-slash) No inputs", description: "Run without inputs", inputs: [] };
  const items = [
    ...candidates.map((candidate) => ({
      label: candidate.label,
      description: describeInputs(candidate.inputs),
      detail: vscode.workspace.asRelativePath(candidate.detail),
      inputs: candidate.inputs,
    })),
    none,
    browse,
  ];
  const picked = await vscode.window.showQuickPick(items, {
    title: `Sample data for ${path.basename(scriptPath)}`,
    placeHolder:
      candidates.length > 0
        ? "Pick the inputs to run the script with"
        : "No samples/ directory found; browse for input files",
    matchOnDescription: true,
    matchOnDetail: true,
  });
  if (!picked) {
    return undefined;
  }
  if (!picked.browse) {
    return { inputs: picked.inputs };
  }
  const samplesDir = path.join(path.dirname(scriptPath), "samples");
  const files = await vscode.window.showOpenDialog({
    canSelectMany: true,
    canSelectFiles: true,
    canSelectFolders: false,
    defaultUri: vscode.Uri.file(fs.existsSync(samplesDir) ? samplesDir : path.dirname(scriptPath)),
    openLabel: "Use as inputs",
    title: "One file is the payload; several are named by their file names (vars.json is vars)",
  });
  if (!files || files.length === 0) {
    return undefined;
  }
  return { inputs: inputsFromFiles(files.map((file) => file.fsPath)) };
}

function runLina(command, args, cwd, token) {
  return new Promise((resolve) => {
    const child = spawn(command, args, { cwd, env: process.env, windowsHide: true });
    const stdout = [];
    const stderr = [];
    child.stdout.on("data", (chunk) => stdout.push(chunk));
    child.stderr.on("data", (chunk) => stderr.push(chunk));
    const cancel = token.onCancellationRequested(() => child.kill());
    child.on("error", (error) => {
      cancel.dispose();
      resolve({ code: -1, stdout: "", stderr: String(error.message || error) });
    });
    child.on("close", (code) => {
      cancel.dispose();
      resolve({
        code: code ?? -1,
        stdout: Buffer.concat(stdout).toString("utf8"),
        stderr: Buffer.concat(stderr).toString("utf8"),
      });
    });
  });
}

// `--diagnostics json` writes one JSON object per line; anything else is
// passed through.
function formatDiagnostics(stderr, scriptPath) {
  return stderr
    .split(/\r?\n/)
    .filter((line) => line.trim())
    .map((line) => {
      try {
        const diagnostic = JSON.parse(line);
        const file = diagnostic.file ? path.basename(diagnostic.file) : path.basename(scriptPath);
        const where = diagnostic.line ? `${file}:${diagnostic.line}:${diagnostic.column ?? 1}: ` : "";
        const help = diagnostic.help ? `\n  help: ${diagnostic.help}` : "";
        return `${where}${diagnostic.severity || "error"}[${diagnostic.code}]: ${diagnostic.message}${help}`;
      } catch {
        return line;
      }
    })
    .join("\n");
}

function registerSampleRun(context, resolveCli) {
  const provider = new OutputProvider();
  const log = vscode.window.createOutputChannel("Lina Run");
  context.subscriptions.push(log, vscode.workspace.registerTextDocumentContentProvider(SCHEME, provider));

  async function run(uri, { choose }) {
    let document;
    if (uri instanceof vscode.Uri) {
      document = await vscode.workspace.openTextDocument(uri);
    } else {
      document = vscode.window.activeTextEditor?.document;
    }
    if (!document || !LANGUAGES.has(document.languageId)) {
      void vscode.window.showWarningMessage("Open a Lina (.lina) script to run it.");
      return;
    }
    if (document.uri.scheme !== "file") {
      void vscode.window.showWarningMessage("Save the script to a file before running it with sample data.");
      return;
    }
    if (document.isDirty && !(await document.save())) {
      return;
    }

    const scriptPath = document.uri.fsPath;
    const folder = vscode.workspace.getWorkspaceFolder(document.uri)?.uri.fsPath;
    const stateKey = STATE_PREFIX + scriptPath;
    let choice = context.workspaceState.get(stateKey);
    if (choose || !isUsableChoice(choice, fs.existsSync)) {
      choice = await pickSampleData(document);
      if (!choice) {
        return;
      }
      await context.workspaceState.update(stateKey, choice);
    }

    const cli = resolveCli(folder);
    if (cli.error) {
      void vscode.window.showErrorMessage(cli.error);
      return;
    }
    const cwd = path.dirname(scriptPath);
    const timeout = vscode.workspace.getConfiguration("lina").get("run.timeout") || "30s";
    const args = [
      ...runArgs({ script: scriptPath, inputs: choice.inputs }),
      "--timeout",
      timeout,
    ];
    log.appendLine(`$ ${cli.path} ${args.join(" ")}   (in ${cwd})`);

    const result = await vscode.window.withProgress(
      {
        location: vscode.ProgressLocation.Window,
        title: `Running ${path.basename(scriptPath)}`,
        cancellable: true,
      },
      (_progress, token) => runLina(cli.path, args, cwd, token)
    );

    const mime = outputMime(document.getText());
    const succeeded = result.code === 0;
    const base = path.basename(scriptPath, path.extname(scriptPath));
    const outputUri = vscode.Uri.from({
      scheme: SCHEME,
      path: `/${base}.${succeeded ? extensionForMime(mime) : "log"}`,
      query: scriptPath,
    });
    let text;
    if (succeeded) {
      text = result.stdout;
      if (result.stderr.trim()) {
        log.appendLine(result.stderr.trimEnd());
      }
    } else {
      const diagnostics = formatDiagnostics(result.stderr, scriptPath) || `lina exited with code ${result.code}`;
      text = `${diagnostics}\n\nInputs: ${describeInputs(choice.inputs)}\n`;
      log.appendLine(diagnostics);
      void vscode.window
        .showErrorMessage(`${path.basename(scriptPath)} failed: ${diagnostics.split("\n")[0]}`, "Choose sample data")
        .then((action) => {
          if (action) {
            void run(document.uri, { choose: true });
          }
        });
    }
    provider.set(outputUri, text);

    let output = await vscode.workspace.openTextDocument(outputUri);
    const languages = await vscode.languages.getLanguages();
    const language = succeeded ? languageForMime(mime, languages) : "plaintext";
    if (output.languageId !== language) {
      output = await vscode.languages.setTextDocumentLanguage(output, language);
    }
    await vscode.window.showTextDocument(output, {
      viewColumn: vscode.ViewColumn.Beside,
      preserveFocus: true,
      preview: true,
    });
  }

  context.subscriptions.push(
    vscode.commands.registerCommand("lina.runWithSampleData", (uri) => run(uri, { choose: false })),
    vscode.commands.registerCommand("lina.chooseSampleData", (uri) => run(uri, { choose: true }))
  );
}

module.exports = { registerSampleRun };

// Resolves the `lina` and `lina-lsp` executables to absolute paths. Pure
// logic: the file system, environment and platform come in as arguments, so
// the module runs under `node --test` without VS Code.

const fs = require("fs");
const nodePath = require("path");
const os = require("os");

function pathApi(platform) {
  return platform === "win32" ? nodePath.win32 : nodePath.posix;
}

function executableName(base, platform) {
  return platform === "win32" ? `${base}.exe` : base;
}

function defaultIsExecutable(platform) {
  return (candidate) => {
    try {
      const stat = fs.statSync(candidate);
      if (!stat.isFile()) {
        return false;
      }
      if (platform !== "win32") {
        fs.accessSync(candidate, fs.constants.X_OK);
      }
      return true;
    } catch {
      return false;
    }
  };
}

// Expands `~`, `~/…`, `${userHome}` and `${workspaceFolder}`. Returns the
// text unchanged when it uses none of them.
function expandVariables(value, { home, workspaceFolder, platform }) {
  const api = pathApi(platform);
  let text = value;
  if (text === "~") {
    text = home;
  } else if (text.startsWith("~/") || (platform === "win32" && text.startsWith("~\\"))) {
    text = api.join(home, text.slice(2));
  }
  text = text.replace(/\$\{userHome\}/g, home);
  if (workspaceFolder) {
    text = text.replace(/\$\{workspaceFolder\}/g, workspaceFolder);
  }
  return text;
}

function isBareCommand(value) {
  return !value.includes("/") && !value.includes("\\");
}

// Looks a bare command name up on PATH and returns an absolute path. Relative
// PATH entries are skipped: they would resolve against the current directory,
// which may be an untrusted workspace.
function findOnPath(name, { env, platform, isExecutable }) {
  const api = pathApi(platform);
  const pathVar = env.PATH ?? env.Path ?? "";
  const extensions =
    platform === "win32"
      ? ["", ...(env.PATHEXT || ".EXE;.CMD;.BAT;.COM").split(";").filter(Boolean)]
      : [""];
  for (const dir of pathVar.split(platform === "win32" ? ";" : ":")) {
    if (!dir || !api.isAbsolute(dir)) {
      continue;
    }
    for (const extension of extensions) {
      const candidate = api.join(dir, name + extension);
      if (isExecutable(candidate)) {
        return candidate;
      }
    }
  }
  return undefined;
}

// Turns a path setting into an absolute path:
// - `~`, `${userHome}` and `${workspaceFolder}` are expanded;
// - an absolute path is used as it is (on Windows, `.exe` is tried too);
// - a bare command name is looked up on PATH;
// - any other relative path is resolved against the first workspace folder,
//   never the process's current directory.
// Returns `{ path }` or `{ error }`.
function resolveConfiguredPath(setting, value, options) {
  const { platform, workspaceFolder, isExecutable } = options;
  const api = pathApi(platform);
  const expanded = expandVariables(value, options);
  if (isBareCommand(expanded)) {
    const found = findOnPath(expanded, options);
    return found ? { path: found } : { error: `${setting} is "${value}", which is not on PATH.` };
  }
  let absolute;
  if (api.isAbsolute(expanded)) {
    absolute = api.normalize(expanded);
  } else if (workspaceFolder) {
    absolute = api.resolve(workspaceFolder, expanded);
  } else if (options.untrusted) {
    return {
      error: `${setting} is the relative path "${value}", which is not resolved in an untrusted workspace. Use an absolute path.`,
    };
  } else {
    return {
      error: `${setting} is the relative path "${value}", but no workspace folder is open to resolve it against. Use an absolute path.`,
    };
  }
  const candidates = [absolute];
  if (platform === "win32" && !/\.exe$/i.test(absolute)) {
    candidates.push(`${absolute}.exe`);
  }
  const found = candidates.find((candidate) => isExecutable(candidate));
  return found
    ? { path: found }
    : { error: `${setting} points to ${absolute}, which is not an executable file.` };
}

// Resolves an executable in this order:
// 1. the setting (`lina.serverPath`, `lina.cliPath`); in an untrusted
//    workspace a relative path or `${workspaceFolder}` is refused, so only
//    an absolute path, a `~` path or a command on PATH is used;
// 2. the binary bundled in the extension's `server/` directory;
// 3. with `autoDetect`, `target/debug` or `target/release` of the Lina
//    repository that contains the extension;
// 4. the command on PATH.
// Binaries inside the opened workspace are only used when a setting names them.
function resolveExecutable(options) {
  const {
    base,
    setting,
    configured,
    defaultValues = [],
    extensionPath,
    autoDetect = false,
    trusted = true,
    platform = process.platform,
    env = process.env,
    home = os.homedir(),
    workspaceFolder,
    prepareBundled,
    isExecutable = defaultIsExecutable(platform),
    missingHint,
  } = options;
  const api = pathApi(platform);
  const lookup = {
    platform,
    env,
    home,
    workspaceFolder: trusted ? workspaceFolder : undefined,
    untrusted: !trusted,
    isExecutable,
  };
  const name = executableName(base, platform);
  const value = (configured || "").trim();

  if (value && !defaultValues.includes(value)) {
    const resolved = resolveConfiguredPath(setting, value, lookup);
    return resolved;
  }

  if (extensionPath) {
    const bundled = api.join(extensionPath, "server", name);
    if (prepareBundled) {
      prepareBundled(bundled);
    }
    if (isExecutable(bundled)) {
      return { path: bundled };
    }
    if (autoDetect) {
      const repository = api.resolve(extensionPath, "..", "..");
      for (const profile of ["debug", "release"]) {
        const candidate = api.join(repository, "target", profile, name);
        if (isExecutable(candidate)) {
          return { path: candidate };
        }
      }
    }
  }

  const found = findOnPath(base, lookup);
  if (found) {
    return { path: found };
  }
  return {
    error: missingHint || `${base} was not found. Install it on PATH or set ${setting} to its absolute path.`,
  };
}

module.exports = {
  defaultIsExecutable,
  executableName,
  expandVariables,
  findOnPath,
  resolveConfiguredPath,
  resolveExecutable,
};

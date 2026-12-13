const assert = require("node:assert/strict");
const { test } = require("node:test");
const { expandVariables, findOnPath, resolveConfiguredPath, resolveExecutable } = require("../lib/paths");

// A fake file system: the set of executable files.
function executables(...files) {
  const set = new Set(files);
  return (candidate) => set.has(candidate);
}

const posix = {
  platform: "linux",
  env: { PATH: "/usr/bin:relative/bin:/opt/lina/bin" },
  home: "/home/ada",
  workspaceFolder: "/work/project",
};

test("expands ~ and variables", () => {
  assert.equal(expandVariables("~", posix), "/home/ada");
  assert.equal(expandVariables("~/bin/lina-lsp", posix), "/home/ada/bin/lina-lsp");
  assert.equal(expandVariables("${userHome}/x", posix), "/home/ada/x");
  assert.equal(expandVariables("${workspaceFolder}/bin/lina", posix), "/work/project/bin/lina");
  assert.equal(expandVariables("~ada/x", posix), "~ada/x");
  const windows = { platform: "win32", home: "C:\\Users\\ada" };
  assert.equal(expandVariables("~\\bin\\lina.exe", windows), "C:\\Users\\ada\\bin\\lina.exe");
});

test("PATH lookup skips relative entries", () => {
  const isExecutable = executables("relative/bin/lina", "/opt/lina/bin/lina");
  assert.equal(findOnPath("lina", { ...posix, isExecutable }), "/opt/lina/bin/lina");
  assert.equal(findOnPath("nope", { ...posix, isExecutable }), undefined);
});

test("PATH lookup on Windows tries PATHEXT", () => {
  const isExecutable = executables("C:\\Tools\\lina-lsp.EXE");
  const found = findOnPath("lina-lsp", {
    platform: "win32",
    env: { Path: ".\\bin;C:\\Tools", PATHEXT: ".COM;.EXE" },
    isExecutable,
  });
  assert.equal(found, "C:\\Tools\\lina-lsp.EXE");
});

test("relative settings resolve against the workspace folder", () => {
  const isExecutable = executables("/work/project/tools/lina-lsp", "/home/ada/bin/lina-lsp");
  assert.deepEqual(resolveConfiguredPath("lina.serverPath", "tools/lina-lsp", { ...posix, isExecutable }), {
    path: "/work/project/tools/lina-lsp",
  });
  assert.deepEqual(resolveConfiguredPath("lina.serverPath", "./tools/../tools/lina-lsp", { ...posix, isExecutable }), {
    path: "/work/project/tools/lina-lsp",
  });
  assert.deepEqual(resolveConfiguredPath("lina.serverPath", "~/bin/lina-lsp", { ...posix, isExecutable }), {
    path: "/home/ada/bin/lina-lsp",
  });
  const noFolder = resolveConfiguredPath("lina.serverPath", "tools/lina-lsp", {
    ...posix,
    workspaceFolder: undefined,
    isExecutable,
  });
  assert.match(noFolder.error, /no workspace folder/);
});

test("Windows paths resolve against the workspace folder and gain .exe", () => {
  const isExecutable = executables("D:\\repo\\target\\debug\\lina-lsp.exe");
  const resolved = resolveConfiguredPath("lina.serverPath", "target\\debug\\lina-lsp", {
    platform: "win32",
    env: {},
    home: "C:\\Users\\ada",
    workspaceFolder: "D:\\repo",
    isExecutable,
  });
  assert.deepEqual(resolved, { path: "D:\\repo\\target\\debug\\lina-lsp.exe" });
});

test("an absolute setting that is not executable is an error", () => {
  const resolved = resolveConfiguredPath("lina.cliPath", "/nope/lina", { ...posix, isExecutable: executables() });
  assert.match(resolved.error, /lina.cliPath points to \/nope\/lina/);
});

test("resolution order: setting, bundled, repository build, PATH", () => {
  const base = {
    base: "lina",
    setting: "lina.cliPath",
    defaultValues: ["lina"],
    extensionPath: "/repo/editors/vscode",
    ...posix,
  };
  const all = executables(
    "/custom/lina",
    "/repo/editors/vscode/server/lina",
    "/repo/target/debug/lina",
    "/usr/bin/lina"
  );
  assert.equal(resolveExecutable({ ...base, configured: "/custom/lina", isExecutable: all }).path, "/custom/lina");
  assert.equal(resolveExecutable({ ...base, configured: "lina", isExecutable: all }).path, "/repo/editors/vscode/server/lina");
  // The bundled executable comes before a repository build, even with autoDetect.
  assert.equal(resolveExecutable({ ...base, autoDetect: true, isExecutable: all }).path, "/repo/editors/vscode/server/lina");
  const noBundle = executables("/repo/target/debug/lina", "/usr/bin/lina");
  assert.equal(resolveExecutable({ ...base, autoDetect: true, isExecutable: noBundle }).path, "/repo/target/debug/lina");
  assert.equal(resolveExecutable({ ...base, isExecutable: noBundle }).path, "/usr/bin/lina");
  assert.match(resolveExecutable({ ...base, isExecutable: executables() }).error, /lina was not found/);
});

test("untrusted workspaces do not resolve relative settings", () => {
  const isExecutable = executables("/work/project/bin/lina-lsp", "/opt/lina-lsp");
  const options = {
    base: "lina-lsp",
    setting: "lina.serverPath",
    extensionPath: "/ext",
    trusted: false,
    ...posix,
    isExecutable,
  };
  assert.match(resolveExecutable({ ...options, configured: "bin/lina-lsp" }).error, /untrusted workspace/);
  assert.match(
    resolveExecutable({ ...options, configured: "${workspaceFolder}/bin/lina-lsp" }).error,
    /untrusted workspace/
  );
  assert.equal(resolveExecutable({ ...options, configured: "/opt/lina-lsp" }).path, "/opt/lina-lsp");
});

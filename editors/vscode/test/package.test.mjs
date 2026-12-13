import assert from "node:assert/strict";
import path from "node:path";
import { test } from "node:test";
import {
  DEFAULT_TARGETS,
  TARGETS,
  archivesFor,
  binaryDirs,
  executableFor,
  findBinary,
  planPackaging,
} from "../scripts/targets.mjs";

test("the default targets", () => {
  assert.deepEqual(DEFAULT_TARGETS, [
    "linux-x64",
    "linux-arm64",
    "alpine-x64",
    "alpine-arm64",
    "darwin-x64",
    "darwin-arm64",
    "win32-x64",
    "win32-arm64",
  ]);
  assert.equal(TARGETS["alpine-arm64"], "aarch64-unknown-linux-musl");
  assert.equal(executableFor("lina-lsp", "win32-arm64"), "lina-lsp.exe");
  assert.equal(executableFor("lina", "darwin-arm64"), "lina");
});

test("release archives per target", () => {
  const names = [
    "lina-0.2.0-x86_64-unknown-linux-gnu.tar.gz",
    "lina-0.2.0-x86_64-unknown-linux-gnu.tar.gz.sha256",
    "lina-lsp-0.2.0-x86_64-unknown-linux-gnu.tar.gz",
    "lina-0.2.0-x86_64-unknown-linux-musl.tar.gz",
    "lina-0.2.0-x86_64-pc-windows-msvc.zip",
    "SHA256SUMS",
  ];
  assert.deepEqual(archivesFor(names, "x86_64-unknown-linux-gnu"), [
    "lina-0.2.0-x86_64-unknown-linux-gnu.tar.gz",
    "lina-lsp-0.2.0-x86_64-unknown-linux-gnu.tar.gz",
  ]);
  assert.deepEqual(archivesFor(names, "x86_64-pc-windows-msvc"), ["lina-0.2.0-x86_64-pc-windows-msvc.zip"]);
  assert.deepEqual(archivesFor(names, "aarch64-apple-darwin"), []);
});

test("binary directories and lookup", () => {
  const bin = path.resolve("/dist");
  const dirs = binaryDirs(bin, "linux-x64", ["lina-0.2.0-x86_64-unknown-linux-gnu", "lina-0.2.0-x86_64-unknown-linux-musl", "other"]);
  assert.deepEqual(dirs, [
    path.join(bin, "x86_64-unknown-linux-gnu", "release"),
    path.join(bin, "x86_64-unknown-linux-gnu", "dist"),
    path.join(bin, "x86_64-unknown-linux-gnu"),
    path.join(bin, "linux-x64"),
    path.join(bin, "lina-0.2.0-x86_64-unknown-linux-gnu"),
  ]);
  const present = new Set([path.join(bin, "lina-0.2.0-x86_64-unknown-linux-gnu", "lina"), path.join(bin, "linux-x64", "lina")]);
  assert.equal(findBinary(dirs, "lina", (file) => present.has(file)), path.join(bin, "linux-x64", "lina"));
  assert.equal(findBinary(dirs, "lina-lsp", (file) => present.has(file)), undefined);
});

test("command-line plans", () => {
  assert.deepEqual(planPackaging({ all: true, "bin-dir": "dist" }).targets, DEFAULT_TARGETS);
  assert.deepEqual(planPackaging({ target: ["linux-x64,darwin-arm64", "linux-x64"] }).targets, ["linux-x64", "darwin-arm64"]);
  assert.match(planPackaging({}).error, /--all or --target/);
  assert.match(planPackaging({ target: ["beos-x64"] }).error, /unknown target beos-x64/);
  assert.match(planPackaging({ all: true, server: "x" }).error, /single --target/);
  const single = planPackaging({ target: ["linux-x64"], server: "lsp", out: "x.vsix" });
  assert.equal(single.server, "lsp");
  assert.equal(single.outDir, ".");
});

'use strict';

// Builds the native module with cargo and copies it to `lina.node`.
// `node scripts/build.js` builds a release; `--debug` a debug build.

const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');

const root = path.join(__dirname, '..');
const debug = process.argv.includes('--debug');
const profile = debug ? 'debug' : 'release';

execFileSync('cargo', ['build', '--manifest-path', path.join(root, 'Cargo.toml'), ...(debug ? [] : ['--release'])], {
  stdio: 'inherit',
});

const file = {
  darwin: 'liblina_node.dylib',
  win32: 'lina_node.dll',
}[process.platform] ?? 'liblina_node.so';
const targetDir = process.env.CARGO_TARGET_DIR ? path.resolve(process.env.CARGO_TARGET_DIR) : path.join(root, 'target');
const built = path.join(targetDir, profile, file);
const dest = path.join(root, 'lina.node');
// Copy to a new file and rename, so a running process that loaded the old
// module keeps its mapping intact.
fs.copyFileSync(built, `${dest}.tmp`);
fs.renameSync(`${dest}.tmp`, dest);
console.log(`${path.relative(process.cwd(), built)} -> ${path.relative(process.cwd(), dest)}`);

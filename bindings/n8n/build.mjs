import { build } from 'esbuild';
import { copyFile, mkdir, rm } from 'node:fs/promises';

await rm('dist', { recursive: true, force: true });
await mkdir('dist');
await build({
  entryPoints: ['Lina.node.ts', 'worker.ts'],
  outdir: 'dist',
  platform: 'node',
  target: 'node22',
  format: 'cjs',
  bundle: true,
  external: ['n8n-workflow'],
});
for (const file of ['lina.wasm', 'THIRD-PARTY-LICENSES.html']) {
  await copyFile('../../playground/' + file, 'dist/' + file);
}
await copyFile('../../website/public/favicon.svg', 'dist/lina.svg');
for (const file of ['LICENSE', 'NOTICE']) await copyFile('../../' + file, 'dist/' + file);

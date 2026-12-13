// Build the editor and workers together. The prebuilt AMD distribution embeds
// its own DOMPurify, so changing the lockfile alone would leave that copy in use.
import { build } from "esbuild";
import { copyFile, rm } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const vs = "node_modules/monaco-editor/esm/vs";
const purify = fileURLToPath(import.meta.resolve("dompurify"));
const outdir = "vendor/vs";
await rm(outdir, { recursive: true, force: true });
const { metafile } = await build({
  entryPoints: {
    editor: `${vs}/editor/editor.main.js`,
    "editor.worker": `${vs}/editor/editor.worker.js`,
    "json.worker": `${vs}/languages/features/json/json.worker.js`,
  },
  outdir,
  bundle: true,
  minify: true,
  splitting: true,
  format: "esm",
  loader: { ".ttf": "file" },
  metafile: true,
  plugins: [{
    name: "monaco-dompurify",
    setup(builder) {
      builder.onResolve({ filter: /\/dompurify\/dompurify\.js$/ }, () => ({ path: purify }));
    },
  }],
});
const inputs = Object.keys(metafile.inputs);
if (!inputs.some((file) => file.startsWith("node_modules/dompurify/"))
    || inputs.some((file) => file.startsWith(`${vs}/base/browser/dompurify/`))) {
  throw new Error("Monaco must use the project's pinned DOMPurify");
}
for (const notice of ["LICENSE", "ThirdPartyNotices.txt"]) {
  await copyFile(`node_modules/monaco-editor/${notice}`, `${outdir}/${notice}`);
}
await copyFile("node_modules/dompurify/LICENSE", `${outdir}/DOMPurify-LICENSE`);

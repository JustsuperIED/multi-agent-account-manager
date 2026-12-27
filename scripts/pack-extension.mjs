import ts from "typescript";
import { build } from "esbuild";
import { readFileSync, realpathSync, writeFileSync } from "node:fs";
import { resolve, dirname, basename, sep, join } from "node:path";
import { fileURLToPath } from "node:url";

const [input, dest] = process.argv.slice(2);
if (!input) throw Error("Usage: npm run extension:pack -- <extension-dir> [output.dhx.json]");
const dir = realpathSync(input);
const { main, version, diehao } = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
if (diehao?.schema !== "diehao.extension/1") throw Error("Missing diehao.extension/1 manifest");
const entry = realpathSync(resolve(dir, main));
if (!entry.startsWith(dir + sep) || !entry.endsWith(".ts")) throw Error("Expected a local .ts entry");
const sdk = fileURLToPath(new URL("../extension-sdk/index.d.ts", import.meta.url));
const program = ts.createProgram([entry, sdk], {
  module: ts.ModuleKind.ESNext,
  moduleResolution: ts.ModuleResolutionKind.Bundler,
  target: ts.ScriptTarget.ES2020,
  types: [],
  strict: true,
  lib: ["lib.es2020.d.ts"],
  noEmit: true
});
const errors = ts.getPreEmitDiagnostics(program);
if (errors.length) {
  console.error(ts.formatDiagnosticsWithColorAndContext(errors, {
    getCanonicalFileName: s => s, getCurrentDirectory: process.cwd, getNewLine: () => "\n"
  }));
  process.exit(1);
}
// Bundle local modules and portable npm dependencies at build time. There is
// no package loader in QuickJS. Only the exact "diehao" module is provided.
const { outputFiles } = await build({
  absWorkingDir: dir,
  entryPoints: [entry],
  bundle: true,
  write: false,
  platform: "neutral",
  mainFields: ["module", "main"],
  format: "cjs",
  target: "es2020",
  charset: "utf8",
  legalComments: "inline",
  plugins: [{
    name: "diehao-runtime",
    setup(builder) {
      builder.onResolve({ filter: /^diehao$/ }, () => ({ path: "diehao", external: true }));
    },
  }],
});
const code = outputFiles[0]?.text;
if (outputFiles.length !== 1 || !code) throw Error("Expected one JavaScript bundle");
const raw = JSON.stringify({ manifest: { ...diehao, version }, code }, null, 2) + "\n";
if (Buffer.byteLength(code) > 120 * 1024 || Buffer.byteLength(raw) > 256 * 1024)
  throw Error("Extension exceeds size limit");
const path = dest || join(dirname(dir), basename(dir) + ".dhx.json");
writeFileSync(path, raw);
console.log(path);

import ts from "typescript";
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
  module: ts.ModuleKind.CommonJS,
  target: ts.ScriptTarget.ES2020,
  types: [],
  strict: true,
  lib: ["lib.es2020.d.ts"],
  noEmitOnError: true
});
const errors = ts.getPreEmitDiagnostics(program);
if (errors.length) {
  console.error(ts.formatDiagnosticsWithColorAndContext(errors, {
    getCanonicalFileName: s => s, getCurrentDirectory: process.cwd, getNewLine: () => "\n"
  }));
  process.exit(1);
}
let code;
program.emit(program.getSourceFile(entry), (_, js) => { code = js; });
if (!code || /require\((?!["']diehao["']\))/.test(code)) throw Error("Only the diehao runtime module is supported");
const raw = JSON.stringify({ manifest: { ...diehao, version }, code }, null, 2) + "\n";
if (Buffer.byteLength(code) > 120 * 1024 || Buffer.byteLength(raw) > 256 * 1024)
  throw Error("Extension exceeds size limit");
const path = dest || join(dirname(dir), basename(dir) + ".dhx.json");
writeFileSync(path, raw);
console.log(path);

// Serve only Code OSS's bundled webview shell. Each panel retains its own
// hostname and upstream parent-origin checks. Never serve workspace files here.
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { once } from "node:events";

const pages = new Map();
for (const file of ["index.html", "fake.html", "service-worker.js"]) {
  const url = new URL("./vs/workbench/contrib/webview/browser/pre/" + file, import.meta.url);
  pages.set("/" + file, await readFile(url));
}
const server = createServer((req, res) => {
  const file = req.url.split("?", 1)[0];
  const data = pages.get(file);
  if (req.method !== "GET" || !data || !/^[0-9a-v]{52}\.diehao\.localhost:\d+$/.test(req.headers.host ?? "")) {
    res.writeHead(404).end();
    return;
  }
  res.writeHead(200, {
    "Content-Type": file.endsWith(".js") ? "text/javascript" : "text/html; charset=utf-8",
    "X-Content-Type-Options": "nosniff",
    "Cache-Control": "no-store",
  }).end(data);
});
server.listen(0, "127.0.0.1");
await once(server, "listening");
export const port = server.address().port;
process.stdin.on("end", () => process.exit(0));
process.stdin.resume();

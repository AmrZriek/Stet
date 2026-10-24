// Static dev server for the browser-only harness. Not part of the app bundle.
// Usage: node crates/stet-desktop/web/tests/serve.mjs   (then open /dev.html)
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join, resolve, sep } from "node:path";

const root = resolve(import.meta.dirname, "..");
const types = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".json": "application/json",
};

const port = Number(process.env.PORT || 7420);
const server = createServer(async (request, response) => {
  try {
    const url = new URL(request.url || "/", "http://127.0.0.1");
    let pathname = decodeURIComponent(url.pathname);
    if (pathname === "/") pathname = "/dev.html";
    const file = resolve(join(root, pathname));
    if (!file.startsWith(root + sep)) {
      response.writeHead(403).end("forbidden");
      return;
    }
    const body = await readFile(file);
    response.writeHead(200, { "content-type": types[extname(file)] || "application/octet-stream" });
    response.end(body);
  } catch {
    response.writeHead(404).end("not found");
  }
});

server.listen(port, "127.0.0.1", () => {
  console.log("Stet dev harness: http://127.0.0.1:" + port + "/dev.html");
  console.log("Views: ?view=review|history|settings|chat|about|welcome  +  &page=writing  +  &scenario=busy|error|conflict|update|import|chat-messages|history-off");
});

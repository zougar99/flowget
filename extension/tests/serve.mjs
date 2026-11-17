// A tiny static server for the extension test pages.
//
// It serves the `chrome` folder (the extension itself) and the `tests` folder
// from one origin, so the test page can fetch `content.js` and run it exactly
// as the browser would run a content script.
//
//   node tests/serve.mjs [port]
//
// It prints "LISTENING <port>" when it is ready.

import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const extensionDir = path.resolve(here, "..");
const testsDir = path.join(extensionDir, "tests");

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8"
};

function resolveFile(urlPath) {
  const clean = decodeURIComponent(urlPath.split("?")[0].split("#")[0]);
  const rel = clean === "/" ? "/tests/youtube-mock.html" : clean;
  const candidates = [
    path.join(extensionDir, rel),
    path.join(testsDir, rel.replace(/^\/tests/, ""))
  ];
  for (const candidate of candidates) {
    if (!candidate.startsWith(extensionDir)) continue;
    if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) {
      return candidate;
    }
  }
  return null;
}

const server = http.createServer((req, res) => {
  const file = resolveFile(req.url || "/");
  if (!file) {
    res.writeHead(404, { "Content-Type": "text/plain" });
    res.end("not found");
    return;
  }
  res.writeHead(200, {
    "Content-Type": TYPES[path.extname(file)] || "application/octet-stream",
    "Cache-Control": "no-store"
  });
  res.end(fs.readFileSync(file));
});

const port = Number(process.argv[2] || 8765);
server.listen(port, "127.0.0.1", () => {
  console.log("LISTENING " + port);
});

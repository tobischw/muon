#!/usr/bin/env node
// The mock marketplace server: a static file server for dist/ that behaves
// like any conforming muon-marketplace/1 host (strong ETags, 304s,
// Cache-Control, JSON errors), plus switches to exercise the client.
//
//   node tools/mock-marketplace/server.mjs [--port 7337] [--host 127.0.0.1]
//       [--root <dir>]       what to serve (default: dist/, so the index is at /v1/index.json)
//       [--delay-ms <n>]     pause between 1 KiB chunks of packages, to watch progress
//       [--fail <id>]        serve <id>'s packages with one byte flipped (a sha256 mismatch)
//
// Run `node tools/mock-marketplace/build.mjs` first, or `pnpm mock-marketplace` for both.

import { createHash } from "node:crypto";
import { existsSync, readFileSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, extname, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const HERE = dirname(fileURLToPath(import.meta.url));
const CHUNK = 1024;

const CONTENT_TYPES = {
  ".json": "application/json; charset=utf-8",
  ".tgz": "application/gzip",
  ".md": "text/markdown; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
};

/**
 * Start serving `root`. Resolves to the listening `http.Server`.
 * @param {{root: string, port?: number, host?: string, delayMs?: number, failId?: string | null, log?: (line: string) => void}} options
 */
export function startServer({ root, port = 7337, host = "127.0.0.1", delayMs = 0, failId = null, log = () => {} }) {
  const server = createServer((request, response) => {
    handle(request, response, { root: resolve(root), delayMs, failId }).catch((error) => {
      log(`error: ${error.message}`);
      if (!response.headersSent) sendError(response, 500, "internal", error.message);
      else response.destroy();
    });
    response.on("finish", () => log(`${request.method} ${request.url} ${response.statusCode}`));
  });
  return new Promise((ready, fail) => {
    server.once("error", fail);
    server.listen(port, host, () => ready(server));
  });
}

async function handle(request, response, { root, delayMs, failId }) {
  if (request.method !== "GET" && request.method !== "HEAD") {
    response.setHeader("Allow", "GET, HEAD");
    return sendError(response, 405, "method_not_allowed", "Only GET and HEAD are supported");
  }
  const path = filePath(root, new URL(request.url, "http://localhost").pathname);
  if (!path) return sendError(response, 404, "not_found", `Nothing at ${request.url}`);

  let body = readFileSync(path);
  const isPackage = path.endsWith(".tgz");
  if (isPackage && failId && path.split(sep).includes(failId)) {
    body = Buffer.from(body);
    body[body.length - 1] ^= 0xff;
  }
  const etag = `"${createHash("sha256").update(body).digest("hex").slice(0, 32)}"`;
  response.setHeader("ETag", etag);
  response.setHeader("Cache-Control", path.endsWith(`${sep}index.json`) ? "public, max-age=300" : "public, max-age=86400");
  response.setHeader("Content-Type", CONTENT_TYPES[extname(path)] ?? "application/octet-stream");
  if (matchesEtag(request.headers["if-none-match"], etag)) {
    response.writeHead(304);
    return response.end();
  }
  response.setHeader("Content-Length", body.length);
  response.writeHead(200);
  if (request.method === "HEAD") return response.end();
  if (!isPackage || delayMs <= 0) return response.end(body);
  for (let offset = 0; offset < body.length; offset += CHUNK) {
    response.write(body.subarray(offset, offset + CHUNK));
    await new Promise((wake) => setTimeout(wake, delayMs));
  }
  response.end();
}

/** The file under `root` for a URL path, or null; never escapes `root`. */
function filePath(root, pathname) {
  let decoded;
  try {
    decoded = decodeURIComponent(pathname);
  } catch {
    return null;
  }
  const path = normalize(join(root, decoded));
  if (path !== root && !path.startsWith(root + sep)) return null;
  return existsSync(path) && statSync(path).isFile() ? path : null;
}

function matchesEtag(header, etag) {
  return header !== undefined && header.split(",").some((tag) => tag.trim() === etag || tag.trim() === "*");
}

/** The protocol's error shape: `{"error": {"code", "message"}}`. */
function sendError(response, status, code, message) {
  const body = JSON.stringify({ error: { code, message } });
  response.writeHead(status, { "Content-Type": "application/json; charset=utf-8", "Content-Length": Buffer.byteLength(body) });
  response.end(body);
}

async function main() {
  const { values } = parseArgs({
    options: {
      port: { type: "string", default: "7337" },
      host: { type: "string", default: "127.0.0.1" },
      root: { type: "string", default: join(HERE, "dist") },
      "delay-ms": { type: "string", default: "0" },
      fail: { type: "string" },
      quiet: { type: "boolean", default: false },
    },
  });
  if (!existsSync(join(values.root, "v1", "index.json")) && !existsSync(join(values.root, "index.json"))) {
    console.error(`Nothing built in ${values.root}. Run: node tools/mock-marketplace/build.mjs`);
    process.exit(1);
  }
  const server = await startServer({
    root: values.root,
    port: Number(values.port),
    host: values.host,
    delayMs: Number(values["delay-ms"]),
    failId: values.fail ?? null,
    log: values.quiet ? () => {} : (line) => console.log(line),
  });
  const { port } = server.address();
  console.log(`mock marketplace: http://${values.host}:${port}/v1/index.json`);
  if (values.fail) console.log(`serving a bad sha256 for ${values.fail}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    console.error(error.message);
    process.exit(1);
  });
}

// HTTP plumbing shared by every route: JSON and file responses with strong
// ETags and 304s, the protocol's error shape, and bounded request bodies.

import { createHash } from "node:crypto";

/** How long clients may reuse a response (docs/marketplace-protocol.md §4 and §6.5). */
export const CACHE = {
  /** The root document and category counts change rarely. */
  stable: "public, max-age=300",
  /** Search, extension documents and index.json change on every publish or yank. */
  short: "public, max-age=60",
  /** A published version's files never change. */
  immutable: "public, max-age=31536000, immutable",
  none: "no-store",
};

const CONTENT_TYPES = {
  json: "application/json; charset=utf-8",
  tgz: "application/gzip",
  md: "text/markdown; charset=utf-8",
  svg: "image/svg+xml",
  png: "image/png",
};

/** An error with its HTTP status and protocol code; `details` join the error object. */
export class ApiError extends Error {
  constructor(status, code, message, { details = {}, headers = {} } = {}) {
    super(message);
    this.status = status;
    this.code = code;
    this.details = details;
    this.headers = headers;
  }
}

function etagOf(bytes) {
  return `"${createHash("sha256").update(bytes).digest("hex").slice(0, 32)}"`;
}

export function sendJson(request, response, status, value, { cacheControl = CACHE.none, headers = {} } = {}) {
  const body = Buffer.from(`${JSON.stringify(value)}\n`);
  sendBytes(request, response, status, body, { contentType: CONTENT_TYPES.json, cacheControl, headers });
}

/** A published file, by extension: `.tgz`, `.json`, `.md`, `.svg` or `.png`. */
export function sendFile(request, response, body, name) {
  const contentType = CONTENT_TYPES[name.split(".").pop()] ?? "application/octet-stream";
  sendBytes(request, response, 200, body, { contentType, cacheControl: CACHE.immutable });
}

/**
 * Successful GETs carry a strong ETag and answer a matching If-None-Match with
 * 304; HEAD gets the same headers without the body.
 */
function sendBytes(request, response, status, body, { contentType, cacheControl, headers = {} }) {
  for (const [name, value] of Object.entries(headers)) response.setHeader(name, value);
  response.setHeader("Content-Type", contentType);
  response.setHeader("Cache-Control", cacheControl);
  if (status === 200 && isRead(request)) {
    const tag = etagOf(body);
    response.setHeader("ETag", tag);
    if (matchesEtag(request.headers["if-none-match"], tag)) {
      response.writeHead(304);
      return response.end();
    }
  }
  response.setHeader("Content-Length", body.length);
  response.writeHead(status);
  response.end(request.method === "HEAD" ? undefined : body);
}

/** The protocol's error body: `{"error": {"code", "message", ...details}}`. */
export function sendError(request, response, error) {
  const body = { error: { code: error.code, message: error.message, ...error.details } };
  sendJson(request, response, error.status, body, { headers: error.headers });
}

function isRead(request) {
  return request.method === "GET" || request.method === "HEAD";
}

function matchesEtag(header, etag) {
  return header !== undefined && header.split(",").some((tag) => tag.trim() === etag || tag.trim() === "*");
}

/**
 * The request body, keeping at most `limit` bytes. The rest is read and
 * dropped rather than left on the socket, so the client gets the error
 * response instead of a reset connection while it is still uploading.
 * @returns {Promise<{body: Buffer, overLimit: boolean}>}
 */
export function readBody(request, limit) {
  return new Promise((done, fail) => {
    const chunks = [];
    let size = 0;
    request.on("data", (chunk) => {
      size += chunk.length;
      if (size <= limit) chunks.push(chunk);
    });
    request.on("end", () => done({ body: Buffer.concat(chunks), overLimit: size > limit }));
    request.on("error", fail);
  });
}

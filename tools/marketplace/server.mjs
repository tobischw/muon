// The local marketplace server: muon-marketplace/1.1 with the server API,
// publishing and yanking, over a data dir (lib/store.mjs). Start it with
// `node tools/marketplace/cli.mjs serve`; tests call startMarketplace.

import { readFileSync } from "node:fs";
import { createServer } from "node:http";

import { LIMITS } from "../mock-marketplace/lib/protocol.mjs";
import { catalogView } from "./lib/catalog.mjs";
import { ApiError, CACHE, readBody, sendError, sendFile, sendJson } from "./lib/http.mjs";
import { createRateLimiter } from "./lib/rate-limit.mjs";
import { parseSearchParams, search } from "./lib/search.mjs";
import { Store } from "./lib/store.mjs";
import { ensureToken, isAuthorized } from "./lib/token.mjs";

export const DEFAULT_PORT = 7338;
export const DEFAULT_HOST = "127.0.0.1";
/** API requests per minute per client: far more than one person browsing needs. */
export const DEFAULT_RATE_LIMIT = 600;
const BASE_PATH = "/v1";

/** Bodies of yank and settings requests: small JSON objects. */
const JSON_BODY_LIMIT = 64 * 1024;

/**
 * Open the data dir and listen. Resolves once the server accepts requests.
 * @param {{dataDir: string, port?: number, host?: string, rateLimit?: number, flushDelayMs?: number, log?: (line: string) => void}} options
 */
export async function startMarketplace({ dataDir, port = DEFAULT_PORT, host = DEFAULT_HOST, rateLimit = DEFAULT_RATE_LIMIT, flushDelayMs, log = () => {} }) {
  const store = Store.open(dataDir, { flushDelayMs });
  const token = ensureToken(dataDir);
  const context = { store, token: token.token, view: currentView(store), allow: createRateLimiter({ perMinute: rateLimit }) };
  const server = createServer((request, response) => {
    response.on("finish", () => log(`${request.method} ${request.url} ${response.statusCode}`));
    handle(request, response, context).catch((error) => {
      const apiError = error instanceof ApiError ? error : new ApiError(500, "internal", "The server failed; its log has the details");
      if (apiError.status >= 500) log(`error: ${error.stack ?? error.message}`);
      if (!response.headersSent) sendError(request, response, apiError);
      else response.destroy();
    });
  });
  await new Promise((ready, fail) => {
    server.once("error", fail);
    server.listen(port, host, ready);
  });
  const urlHost = host.includes(":") ? `[${host}]` : host;
  return {
    url: `http://${urlHost}:${server.address().port}${BASE_PATH}`,
    port: server.address().port,
    dataDir,
    token,
    store,
    /** Stop listening and save unsaved download counts. */
    async close() {
      await new Promise((done) => {
        server.close(done);
        server.closeAllConnections();
      });
      store.close();
    },
  };
}

/** The catalog views, rebuilt only when the store has changed since the last request. */
function currentView(store) {
  let revision = -1;
  let view;
  return () => {
    if (revision !== store.revision) {
      view = catalogView(store);
      revision = store.revision;
    }
    return view;
  };
}

const ROUTES = [
  { method: "GET", path: /^\/$/, limited: true, handle: ({ reply, view }) => reply(view().root, CACHE.stable) },
  { method: "GET", path: /^\/index\.json$/, handle: ({ reply, view }) => reply(view().index, CACHE.short) },
  {
    method: "GET",
    path: /^\/search$/,
    limited: true,
    handle: ({ reply, url, view }) => reply(search(view().entries, view().featured, parseSearchParams(url.searchParams)), CACHE.short),
  },
  { method: "GET", path: /^\/categories$/, limited: true, handle: ({ reply, view }) => reply(view().categories, CACHE.stable) },
  {
    method: "GET",
    path: /^\/extensions\/([^/]+)$/,
    limited: true,
    handle: ({ reply, params: [id], view }) => reply(found(view().documents.get(id), `No extension ${id}`), CACHE.short),
  },
  {
    // The optional single-entry index (§2), as the static mock serves it.
    method: "GET",
    path: /^\/extensions\/([^/]+)\/index\.json$/,
    handle: ({ reply, params: [id], view }) => reply(found(view().entryById.get(id), `No listed extension ${id}`), CACHE.short),
  },
  { method: "GET", path: /^\/extensions\/([^/]+)\/([^/]+)\/([^/]+)$/, handle: servePackageFile },
  { method: "POST", path: /^\/publish$/, limited: true, handle: publish },
  { method: "POST", path: /^\/extensions\/([^/]+)\/([^/]+)\/yank$/, limited: true, handle: (context) => setYanked(context, true) },
  { method: "POST", path: /^\/extensions\/([^/]+)\/([^/]+)\/unyank$/, limited: true, handle: (context) => setYanked(context, false) },
  { method: "PATCH", path: /^\/marketplace$/, limited: true, handle: updateSettings },
];

async function handle(request, response, context) {
  const url = new URL(request.url, "http://localhost");
  const path = url.pathname === BASE_PATH ? "/" : url.pathname.startsWith(`${BASE_PATH}/`) ? url.pathname.slice(BASE_PATH.length) : null;
  const matches = path === null ? [] : ROUTES.map((route) => ({ route, params: route.path.exec(path) })).filter((m) => m.params);
  if (matches.length === 0) throw new ApiError(404, "not_found", `Nothing at ${url.pathname}`);
  const method = request.method === "HEAD" ? "GET" : request.method;
  const match = matches.find((m) => m.route.method === method);
  if (!match) {
    const allow = [...new Set(matches.flatMap((m) => (m.route.method === "GET" ? ["GET", "HEAD"] : [m.route.method])))].join(", ");
    throw new ApiError(405, "method_not_allowed", `${request.method} isn't allowed here; use ${allow}`, { headers: { Allow: allow } });
  }
  if (match.route.limited) {
    const verdict = context.allow(request.socket.remoteAddress ?? "");
    if (!verdict.allowed) {
      throw new ApiError(429, "rate_limited", `Too many requests; try again in ${verdict.retryAfterSeconds} s`, {
        headers: { "Retry-After": String(verdict.retryAfterSeconds) },
      });
    }
  }
  const params = match.params.slice(1).map(decodeSegment);
  const reply = (value, cacheControl, status = 200) => sendJson(request, response, status, value, { cacheControl });
  await match.route.handle({ ...context, request, response, url, params, reply });
}

function servePackageFile({ request, response, params: [id, version, name], store }) {
  const path = store.packageFile(id, version, name);
  if (!path) throw new ApiError(404, "not_found", `No file ${name} in ${id} ${version}`);
  sendFile(request, response, readFileSync(path), name);
  if (request.method === "GET" && response.statusCode === 200 && name.endsWith(".tgz")) store.countDownload(id);
}

/** POST /publish: a raw .tgz body (docs/marketplace-protocol.md §6.7). */
async function publish({ request, url, store, token, reply }) {
  requireToken(request, token);
  const options = importOptions(url.searchParams);
  const { body, overLimit } = await readBody(request, LIMITS.archiveBytes);
  if (overLimit) throw new ApiError(413, "payload_too_large", `Packages are at most ${LIMITS.archiveBytes} bytes`);
  reply(store.publish(body, options), CACHE.none, 201);
}

/**
 * `publishedAt` and `downloads` carry history over when importing from
 * elsewhere (the CLI's `seed`); a normal publish leaves them out.
 */
function importOptions(params) {
  const options = {};
  const publishedAt = params.get("publishedAt");
  if (publishedAt !== null) {
    if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})$/.test(publishedAt) || Number.isNaN(Date.parse(publishedAt))) {
      throw new ApiError(400, "bad_request", "publishedAt must be an RFC 3339 date-time");
    }
    options.publishedAt = publishedAt;
  }
  const downloads = params.get("downloads");
  if (downloads !== null) {
    if (!/^\d+$/.test(downloads) || !Number.isSafeInteger(Number(downloads))) throw new ApiError(400, "bad_request", "downloads must be a whole number");
    options.downloads = Number(downloads);
  }
  return options;
}

/** POST /extensions/<id>/<version>/yank with an optional `{"reason"}`, or /unyank. */
async function setYanked({ request, params: [id, version], store, token, reply }, yanked) {
  requireToken(request, token);
  const body = await readJsonBody(request);
  const reason = typeof body?.reason === "string" ? body.reason.slice(0, 500) : undefined;
  reply(store.setYanked(id, version, yanked, reason), CACHE.none);
}

/** PATCH /marketplace with `{"featured"?, "verifiedPublishers"?}`. */
async function updateSettings({ request, store, token, reply }) {
  requireToken(request, token);
  const body = await readJsonBody(request);
  if (typeof body !== "object" || body === null || Array.isArray(body)) throw new ApiError(400, "bad_request", "Send a JSON object");
  reply(store.updateSettings(body), CACHE.none);
}

/** A small JSON body, or null when there is none. */
async function readJsonBody(request) {
  const { body, overLimit } = await readBody(request, JSON_BODY_LIMIT);
  if (overLimit) throw new ApiError(413, "payload_too_large", `Bodies here are at most ${JSON_BODY_LIMIT} bytes`);
  if (body.length === 0) return null;
  try {
    return JSON.parse(body.toString("utf8"));
  } catch {
    throw new ApiError(400, "bad_request", "The body isn't valid JSON");
  }
}

function requireToken(request, token) {
  if (!isAuthorized(request.headers.authorization, token)) {
    throw new ApiError(401, "unauthorized", "Send the publisher token as Authorization: Bearer <token>", {
      headers: { "WWW-Authenticate": 'Bearer realm="muon-marketplace"' },
    });
  }
}

function found(value, message) {
  if (!value) throw new ApiError(404, "not_found", message);
  return value;
}

function decodeSegment(segment) {
  try {
    return decodeURIComponent(segment);
  } catch {
    throw new ApiError(404, "not_found", `Can't read the path segment ${segment}`);
  }
}

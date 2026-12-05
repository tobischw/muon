// HTTP behavior and conformance: the static index, caching, errors, rate
// limits, path safety, and validate.mjs at both levels against a seeded server.

import assert from "node:assert/strict";
import { after, before, test } from "node:test";

import { loadSchema, validateDef } from "../../mock-marketplace/lib/schema.mjs";
import { discoverApi, validateMarketplace, validateServerApi } from "../../mock-marketplace/validate.mjs";
import { getJson, paperThemePackage, post, startSeededServer, startTestServer, tempDataDir } from "./helpers.mjs";

const apiSchema = loadSchema("marketplace-api.schema.json");
let marketplace;

before(async () => {
  marketplace = await startSeededServer();
  // One yanked version, so parity checks cover the difference between the index and documents.
  const paper = (manifest) => ({ ...manifest, version: "1.2.0" });
  assert.equal((await post(marketplace, "publish", paperThemePackage(paper))).status, 201);
  assert.equal((await post(marketplace, "extensions/muon-samples.paper-theme/1.2.0/yank")).status, 200);
});

after(() => marketplace.stop());

test("index.json conforms to muon-marketplace/1, packages included, and advertises the API", async () => {
  assert.deepEqual(await validateMarketplace(marketplace.url), []);
  const index = (await getJson(`${marketplace.url}/index.json`)).body;
  assert.deepEqual(index.capabilities, { search: "search", extension: "extensions/{id}", categories: "categories", ratings: "extensions/{id}/ratings" });
  assert.ok(index.extensions.every((entry) => entry.versions.every((v) => !v.yanked)));
});

test("each index entry equals its search item, its single-entry index and its document minus yanked versions", async () => {
  const index = (await getJson(`${marketplace.url}/index.json`)).body;
  const items = (await getJson(`${marketplace.url}/search?pageSize=50`)).body.items;
  assert.equal(items.length, index.extensions.length);
  for (const entry of index.extensions) {
    assert.deepEqual(items.find((item) => item.id === entry.id), entry);
    assert.deepEqual((await getJson(`${marketplace.url}/extensions/${entry.id}/index.json`)).body, entry);
    const document = (await getJson(`${marketplace.url}/extensions/${entry.id}`)).body;
    assert.deepEqual({ ...document, versions: document.versions.filter((v) => !v.yanked) }, entry);
  }
  const paper = (await getJson(`${marketplace.url}/extensions/muon-samples.paper-theme`)).body;
  assert.deepEqual(paper.versions.map((v) => v.version), ["1.2.0", "1.1.0", "1.0.0"]);
});

test("API responses match the API schema", async () => {
  const checks = [
    ["/", "rootDocument"],
    ["/search?q=theme", "searchResponse"],
    ["/extensions/muon-samples.paper-theme", "extensionDocument"],
    ["/categories", "categoriesResponse"],
    ["/extensions/acme.missing", "error"],
  ];
  for (const [path, def] of checks) {
    const { body } = await getJson(`${marketplace.url}${path}`);
    assert.deepEqual(validateDef(apiSchema, def, body), [], path);
  }
  const root = (await getJson(`${marketplace.url}`)).body;
  const index = (await getJson(`${marketplace.url}/index.json`)).body;
  assert.equal(root.extensionCount, index.extensions.length);
  assert.equal(root.protocol, "muon-marketplace/1.1");
  const themes = (await getJson(`${marketplace.url}/categories`)).body.categories.find((c) => c.id === "themes");
  assert.equal(themes.count, index.extensions.filter((e) => e.categories.includes("themes")).length);
});

test("strong ETags, 304s and Cache-Control on every kind of response", async () => {
  const { body: entry } = await getJson(`${marketplace.url}/extensions/muon-samples.fetch`);
  const cases = [
    ["/", "public, max-age=300"],
    ["/categories", "public, max-age=300"],
    ["/index.json", "public, max-age=60"],
    ["/search?q=fetch", "public, max-age=60"],
    ["/extensions/muon-samples.fetch", "public, max-age=60"],
    [`/${entry.versions[0].download}`, "public, max-age=31536000, immutable"],
    [`/${entry.versions[0].manifest}`, "public, max-age=31536000, immutable"],
  ];
  for (const [path, cacheControl] of cases) {
    const first = await fetch(`${marketplace.url}${path}`);
    assert.equal(first.status, 200, path);
    assert.equal(first.headers.get("cache-control"), cacheControl, path);
    const etag = first.headers.get("etag");
    assert.match(etag, /^"[0-9a-f]{32}"$/, path);
    const again = await fetch(`${marketplace.url}${path}`, { headers: { "If-None-Match": etag } });
    assert.equal(again.status, 304, path);
  }
});

test("HEAD works; other methods get 405 with Allow", async () => {
  const head = await fetch(`${marketplace.url}/search`, { method: "HEAD" });
  assert.equal(head.status, 200);
  assert.equal(await head.text(), "");
  for (const [method, path, allow] of [
    ["POST", "/search", "GET, HEAD"],
    ["DELETE", "/extensions/muon-samples.fetch", "GET, HEAD"],
    ["GET", "/publish", "POST"],
    ["PUT", "/marketplace", "PATCH"],
  ]) {
    const response = await fetch(`${marketplace.url}${path}`, { method });
    assert.equal(response.status, 405, `${method} ${path}`);
    assert.equal(response.headers.get("allow"), allow);
    assert.equal((await response.json()).error.code, "method_not_allowed");
  }
});

test("missing things get 404 not_found, and paths never leave the data dir", async () => {
  const base = new URL(marketplace.url).origin;
  for (const path of [
    "/v1/extensions/acme.missing",
    "/v1/nothing",
    "/index.json",
    "/v1/extensions/muon-samples.fetch/1.0.0/missing.md",
    "/v1/extensions/muon-samples.fetch/1.0.0/..%2F..%2F..%2Fpublisher-token",
    "/v1/extensions/..%2F..%2Fpublisher-token/1.0.0/x",
    "/v1/extensions/muon-samples.fetch/..%2F..%2F..%2Fmarketplace.json/x",
    "/v1/extensions/muon-samples.fetch/1.0.0/%2e%2e%2f%2e%2e%2fmarketplace.json",
    "/v1/extensions/muon-samples.fetch/1.0.0/%E0%A4%A",
  ]) {
    const response = await fetch(`${base}${path}`);
    assert.equal(response.status, 404, path);
    assert.equal((await response.json()).error.code, "not_found", path);
  }
});

test("validate.mjs finds the API and passes the server level", async () => {
  const root = await discoverApi(marketplace.url);
  assert.ok(root);
  assert.deepEqual(await validateServerApi(marketplace.url, root), []);
  const broken = { ...root, capabilities: { ...root.capabilities, search: "nowhere" } };
  assert.ok((await validateServerApi(marketplace.url, broken)).some((problem) => problem.includes("HTTP 404")));
});

test("the API answers 429 with Retry-After past the rate limit, but files are never limited", async (t) => {
  const temp = tempDataDir();
  const limited = await startTestServer({ dataDir: temp.dataDir, rateLimit: 3 });
  t.after(async () => {
    await limited.close();
    temp.remove();
  });
  const statuses = [];
  for (let i = 0; i < 4; i++) statuses.push((await fetch(`${limited.url}/search`)).status);
  assert.deepEqual(statuses, [200, 200, 200, 429]);
  const response = await fetch(`${limited.url}/`);
  assert.equal(response.status, 429);
  assert.equal((await response.json()).error.code, "rate_limited");
  assert.ok(Number(response.headers.get("retry-after")) >= 1);
  assert.equal((await fetch(`${limited.url}/index.json`)).status, 200);
});

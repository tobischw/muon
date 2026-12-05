// Ratings: summaries in every view, one rating per client, validation, a
// client's own rating, sort=rating, the rating limit and the sample ratings,
// against a server seeded with the samples and their sample ratings.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";

import { loadSchema, validateDef } from "../../mock-marketplace/lib/schema.mjs";
import { setSampleRatings } from "../lib/client.mjs";
import { bayesianScore, summarize } from "../lib/ratings.mjs";
import { seedMarketplace } from "../lib/seed.mjs";
import { getJson, startSeededServer, startTestServer, tempDataDir } from "./helpers.mjs";

const apiSchema = loadSchema("marketplace-api.schema.json");
const SAMPLES = JSON.parse(readFileSync(new URL("../sample-ratings.json", import.meta.url), "utf8")).ratings;
const FETCH = "muon-samples.fetch"; // has no sample ratings
const MIKA = "muon-samples.mika"; // one sample rating of 5
let marketplace;

before(async () => {
  marketplace = await startSeededServer();
});

after(() => marketplace.stop());

const client = (n) => `test-client-${String(n).padStart(4, "0")}`;

function rate(id, body, base = marketplace.url) {
  return fetch(`${base}/extensions/${id}/ratings`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: typeof body === "string" ? body : JSON.stringify(body),
  });
}

const mine = async (id, who) => getJson(`${marketplace.url}/extensions/${id}/ratings/mine?client=${encodeURIComponent(who)}`);
const ratingOf = async (id) => (await getJson(`${marketplace.url}/extensions/${id}`)).body.rating;

test("the sample ratings show in index.json, search and documents alike; unrated entries have none", async () => {
  const index = (await getJson(`${marketplace.url}/index.json`)).body.extensions;
  const items = (await getJson(`${marketplace.url}/search?pageSize=50`)).body.items;
  for (const entry of index) {
    const expected = SAMPLES[entry.id] ? summarize(Object.entries(SAMPLES[entry.id]).flatMap(([stars, n]) => Array(n).fill({ stars: Number(stars) }))) : null;
    assert.deepEqual(entry.rating, expected ? { average: expected.average, count: expected.count } : undefined, entry.id);
    assert.deepEqual(items.find((item) => item.id === entry.id).rating, entry.rating);
    assert.deepEqual(await ratingOf(entry.id), entry.rating);
  }
  assert.deepEqual((await getJson(`${marketplace.url}/index.json`)).body.extensions.find((e) => e.id === "muon-samples.guardrails").rating, {
    average: 4.6,
    count: 200,
  });
  assert.ok(!("rating" in index.find((e) => e.id === FETCH)));
});

test("a client's rating counts once: rating again replaces it", async () => {
  const first = await rate(FETCH, { stars: 4, version: "1.0.0", client: client(1) });
  assert.equal(first.status, 200);
  assert.equal(first.headers.get("cache-control"), "no-store");
  assert.deepEqual(await first.json(), { rating: { average: 4, count: 1 }, stars: 4 });
  const again = await (await rate(FETCH, { stars: 2, version: "1.0.0", client: client(1) })).json();
  assert.deepEqual(again, { rating: { average: 2, count: 1 }, stars: 2 });
  const other = await (await rate(FETCH, { stars: 5, version: "1.0.0", client: client(2) })).json();
  assert.deepEqual(other.rating, { average: 3.5, count: 2 });
  assert.deepEqual(await ratingOf(FETCH), { average: 3.5, count: 2 });
  const item = (await getJson(`${marketplace.url}/search?q=fetch`)).body.items.find((i) => i.id === FETCH);
  assert.deepEqual(item.rating, { average: 3.5, count: 2 });
});

test("averages are rounded to one decimal", async () => {
  const id = "muon-samples.git-commands";
  for (const [n, stars] of [[1, 5], [2, 4], [3, 4]]) await rate(id, { stars, version: "1.0.0", client: client(100 + n) });
  assert.deepEqual(await ratingOf(id), { average: 4.3, count: 3 });
});

test("bad ratings get 400 bad_request, unknown extensions and versions 404, big bodies 413", async () => {
  const good = { stars: 3, version: "1.0.0", client: client(3) };
  const bad = [
    { ...good, stars: 0 },
    { ...good, stars: 6 },
    { ...good, stars: 2.5 },
    { ...good, stars: "3" },
    { ...good, client: "short" },
    { ...good, client: "has spaces in it" },
    { ...good, client: undefined },
    { ...good, version: "" },
    "{not json",
    "[]",
    "",
  ];
  for (const body of bad) {
    const response = await rate(FETCH, body);
    assert.equal(response.status, 400, JSON.stringify(body));
    const error = await response.json();
    assert.equal(error.error.code, "bad_request");
    assert.deepEqual(validateDef(apiSchema, "error", error), []);
  }
  for (const [id, body] of [
    [FETCH, { ...good, version: "9.9.9" }],
    ["acme.missing", good],
  ]) {
    const response = await rate(id, body);
    assert.equal(response.status, 404);
    assert.equal((await response.json()).error.code, "not_found");
  }
  const huge = await rate(FETCH, { ...good, padding: "x".repeat(5000) });
  assert.equal(huge.status, 413);
  assert.equal((await mine(FETCH, client(3))).body.stars, null, "nothing was stored");
});

test("any published version can be rated, not just the newest", async () => {
  const response = await rate("muon-samples.paper-theme", { stars: 5, version: "1.0.0", client: client(4) });
  assert.equal(response.status, 200);
});

test("mine: a client's stars, null before it rates; the client id is required", async () => {
  assert.deepEqual((await mine(MIKA, client(5))).body, { stars: null });
  await rate(MIKA, { stars: 3, version: "1.0.0", client: client(5) });
  const response = await mine(MIKA, client(5));
  assert.deepEqual([response.status, response.body], [200, { stars: 3 }]);
  assert.equal(response.headers.get("cache-control"), "no-store");
  assert.deepEqual(validateDef(apiSchema, "myRatingResponse", response.body), []);
  assert.deepEqual(validateDef(apiSchema, "myRatingResponse", { stars: null }), []);
  assert.equal((await getJson(`${marketplace.url}/extensions/${MIKA}/ratings/mine`)).status, 400);
  assert.equal((await mine(MIKA, "bad id")).status, 400);
  assert.equal((await mine("acme.missing", client(5))).status, 404);
});

test("rating responses match the API schema", async () => {
  const body = await (await rate(FETCH, { stars: 1, version: "1.0.0", client: client(6) })).json();
  assert.deepEqual(validateDef(apiSchema, "ratingResponse", body), []);
  assert.deepEqual(validateDef(apiSchema, "ratingRequest", { stars: 1, version: "1.0.0", client: client(6) }), []);
  assert.deepEqual((await getJson(`${marketplace.url}/`)).body.capabilities.ratings, "extensions/{id}/ratings");
});

test("other methods on the ratings paths get 405 with Allow", async () => {
  for (const [method, path, allow] of [
    ["GET", `/extensions/${FETCH}/ratings`, "POST"],
    ["POST", `/extensions/${FETCH}/ratings/mine`, "GET, HEAD"],
    ["GET", `/extensions/${FETCH}/sample-ratings`, "PUT"],
  ]) {
    const response = await fetch(`${marketplace.url}${path}`, { method });
    assert.equal(response.status, 405, `${method} ${path}`);
    assert.equal(response.headers.get("allow"), allow);
  }
});

test("bayesianScore: one 5-star rating ranks below 200 averaging 4.6", () => {
  const one = bayesianScore({ count: 1, sum: 5 });
  const many = bayesianScore({ count: 200, sum: 920 });
  assert.equal(one, 3.75);
  assert.ok(many > 4.5 && many < 4.6);
  assert.ok(many > one);
  assert.equal(bayesianScore({ count: 0, sum: 0 }), 3.5);
});

test("sort=rating: rated by Bayesian score, then more ratings, then unrated by name", async () => {
  const items = [];
  for (let page = 1; page; ) {
    const result = (await getJson(`${marketplace.url}/search?sort=rating&pageSize=4&page=${page}`)).body;
    items.push(...result.items);
    page = result.nextPage;
  }
  const index = (await getJson(`${marketplace.url}/index.json`)).body.extensions;
  assert.equal(items.length, index.length);
  assert.equal(new Set(items.map((i) => i.id)).size, index.length);
  const rated = items.filter((i) => i.rating);
  const unrated = items.slice(rated.length);
  assert.ok(unrated.every((i) => !i.rating), "unrated entries come last");
  const score = (i) => bayesianScore({ count: i.rating.count, sum: i.rating.average * i.rating.count });
  for (let i = 1; i < rated.length; i++) assert.ok(score(rated[i - 1]) >= score(rated[i]) - 0.05, `${rated[i - 1].id} before ${rated[i].id}`);
  for (let i = 1; i < unrated.length; i++) assert.ok(unrated[i - 1].displayName.toLowerCase() <= unrated[i].displayName.toLowerCase());
  const ids = rated.map((i) => i.id);
  assert.equal(ids[0], "muon-samples.guardrails");
  assert.ok(ids.indexOf("muon-samples.guardrails") < ids.indexOf(MIKA), "200 ratings of 4.6 beat a single 5");
});

test("ratings past the rating limit get 429 with Retry-After; reads aren't affected", async (t) => {
  const temp = tempDataDir();
  const limited = await startTestServer({ dataDir: temp.dataDir, ratingLimit: 2 });
  t.after(async () => {
    await limited.close();
    temp.remove();
  });
  await seedMarketplace({ url: limited.url, token: limited.token.token, ratings: {} });
  const statuses = [];
  for (let i = 0; i < 3; i++) statuses.push((await rate(FETCH, { stars: 4, version: "1.0.0", client: client(i) }, limited.url)).status);
  assert.deepEqual(statuses, [200, 200, 429]);
  const response = await rate(FETCH, { stars: 4, version: "1.0.0", client: client(9) }, limited.url);
  assert.equal((await response.json()).error.code, "rate_limited");
  assert.ok(Number(response.headers.get("retry-after")) >= 1);
  assert.equal((await fetch(`${limited.url}/extensions/${FETCH}/ratings/mine?client=${client(0)}`)).status, 200);
});

test("sample ratings: seeding twice changes nothing, and real ratings stay", async (t) => {
  const temp = tempDataDir();
  const server = await startTestServer({ dataDir: temp.dataDir });
  t.after(async () => {
    await server.close();
    temp.remove();
  });
  const seed = () => seedMarketplace({ url: server.url, token: server.token.token });
  const first = await seed();
  assert.deepEqual(first.rated.sort(), Object.keys(SAMPLES).sort());
  await rate(MIKA, { stars: 1, version: "1.0.0", client: client(7) }, server.url);
  const before = readFileSync(`${temp.dataDir}/ratings/${MIKA}.json`, "utf8");
  const etag = (await fetch(`${server.url}/index.json`)).headers.get("etag");
  await seed();
  assert.equal(readFileSync(`${temp.dataDir}/ratings/${MIKA}.json`, "utf8"), before, "unchanged on disk");
  assert.equal((await fetch(`${server.url}/index.json`)).headers.get("etag"), etag);
  const rating = (await getJson(`${server.url}/extensions/${MIKA}`)).body.rating;
  assert.deepEqual(rating, { average: 3, count: 2 }, "the sample 5 and the real 1");

  // New counts replace the old samples but not the real rating.
  const changed = await setSampleRatings(server.url, server.token.token, MIKA, { 4: 2 });
  assert.deepEqual(changed, { rating: { average: 3, count: 3 }, samples: 2 });
  assert.equal((await getJson(`${server.url}/extensions/${MIKA}/ratings/mine?client=${client(7)}`)).body.stars, 1);

  await assert.rejects(setSampleRatings(server.url, "wrong", MIKA, { 5: 1 }), { status: 401 });
  await assert.rejects(setSampleRatings(server.url, server.token.token, "acme.missing", { 5: 1 }), { status: 404 });
  await assert.rejects(setSampleRatings(server.url, server.token.token, MIKA, { 6: 1 }), { status: 400 });
});

test("ratings survive a restart", async (t) => {
  const temp = tempDataDir();
  let second;
  t.after(async () => {
    await second?.close();
    temp.remove();
  });
  const first = await startTestServer({ dataDir: temp.dataDir });
  await seedMarketplace({ url: first.url, token: first.token.token, ratings: {} });
  await rate(FETCH, { stars: 5, version: "1.0.0", client: client(8) }, first.url);
  await first.close();
  second = await startTestServer({ dataDir: temp.dataDir });
  assert.deepEqual((await getJson(`${second.url}/extensions/${FETCH}`)).body.rating, { average: 5, count: 1 });
});

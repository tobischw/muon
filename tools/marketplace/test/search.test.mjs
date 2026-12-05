// Search (docs/marketplace-protocol.md §6.2): ranking, filters, sorts and
// pages, against a server seeded with the sample extensions plus one
// fixture whose only Muon 0.x-compatible version is yanked.

import assert from "node:assert/strict";
import { after, before, test } from "node:test";

import { contributesAny, parseKinds } from "../../mock-marketplace/lib/contributes.mjs";
import { relevance } from "../lib/search.mjs";
import { getJson, paperThemePackage, post, startSeededServer } from "./helpers.mjs";

const FORK = "acme.paper-fork";
let marketplace;
let total;

before(async () => {
  marketplace = await startSeededServer();
  const fork = (version, range) => (manifest) => ({
    ...manifest,
    id: FORK,
    version,
    displayName: "Paper fork",
    publisher: { displayName: "Acme" },
    engines: { muon: range },
  });
  for (const [version, range] of [["1.0.0", ">=0.1.0"], ["2.0.0", ">=9.0.0"]]) {
    assert.equal((await post(marketplace, "publish", paperThemePackage(fork(version, range)))).status, 201);
  }
  assert.equal((await post(marketplace, `extensions/${FORK}/1.0.0/yank`)).status, 200);
  total = (await getJson(`${marketplace.url}/index.json`)).body.extensions.length;
});

after(() => marketplace.stop());

const searchFor = async (params) => (await getJson(`${marketplace.url}/search?${new URLSearchParams(params)}`)).body;
const ids = (result) => result.items.map((item) => item.id);

/** Every entry for `params`, page by page. */
async function walk(params, pageSize) {
  const items = [];
  for (let page = 1; page; ) {
    const result = await searchFor({ ...params, page, pageSize });
    items.push(...result.items);
    page = result.nextPage;
  }
  return items;
}

test("review ranks Review skills (a name prefix) above Prompt macros (a keyword)", async () => {
  assert.deepEqual(ids(await searchFor({ q: "review" })), ["muon-samples.review-skills", "muon-samples.prompt-macros"]);
  assert.deepEqual(ids(await searchFor({ q: "REVIEW" })), ids(await searchFor({ q: "review" })));
});

test("an exact name comes first, and a name word beats keywords and descriptions", async () => {
  assert.equal(ids(await searchFor({ q: "fetch" }))[0], "muon-samples.fetch");
  const notes = ids(await searchFor({ q: "notes" }));
  assert.equal(notes[0], "muon-samples.session-notes");
  assert.ok(notes.length > 1, "others mention notes in keywords or descriptions");
});

test("relevance: exact id or name, then name prefix, name word, keyword, publisher, description", () => {
  const entry = (displayName, extra = {}) => ({
    id: `acme.${displayName.toLowerCase().replaceAll(" ", "-")}`,
    displayName,
    description: "",
    keywords: [],
    publisher: { id: "acme", displayName: "Acme" },
    ...extra,
  });
  const scores = [
    relevance(entry("Notes"), ["notes"]),
    relevance(entry("Notebook"), ["note"]),
    relevance(entry("Session note"), ["note"]),
    relevance(entry("Memory", { keywords: ["note"] }), ["note"]),
    relevance(entry("Memory", { publisher: { id: "note", displayName: "Note Inc" } }), ["note"]),
    relevance(entry("Memory", { description: "Keeps a note." }), ["note"]),
  ];
  assert.deepEqual([...scores].sort((a, b) => b - a), scores);
  assert.ok(scores.every((score) => score > 0));
  assert.ok(new Set(scores).size === scores.length, `every level scores differently: ${scores}`);
});

test("every term must match; only the last may match the start of a word", async () => {
  // Other samples may mention editors or formats too; this one matches best.
  assert.equal(ids(await searchFor({ q: "format edit" }))[0], "muon-samples.format-on-edit");
  assert.equal(ids(await searchFor({ q: "format ed" }))[0], "muon-samples.format-on-edit");
  assert.ok(!ids(await searchFor({ q: "form edit" })).includes("muon-samples.format-on-edit"));
  assert.equal((await searchFor({ q: "guard zzzz" })).total, 0);
});

test("ties in relevance fall back to downloads, then name, then id", async () => {
  // "s" starts a word in most entries, at many different levels.
  const terms = ["s"];
  const items = await walk({ q: "s" }, 50);
  assert.ok(items.length > 10);
  for (let i = 1; i < items.length; i++) {
    const [a, b] = [items[i - 1], items[i]];
    const [x, y] = [relevance(a, terms), relevance(b, terms)];
    const byName = a.displayName.toLowerCase() < b.displayName.toLowerCase();
    assert.ok(x > y || (x === y && (a.downloads > b.downloads || (a.downloads === b.downloads && byName))), `${a.id} before ${b.id}`);
  }
});

test("browsing lists featured ids first, in order, then by downloads", async () => {
  const items = await walk({}, 50);
  const { featured } = (await getJson(`${marketplace.url}/`)).body;
  assert.deepEqual(items.slice(0, featured.length).map((item) => item.id), featured);
  const rest = items.slice(featured.length);
  for (let i = 1; i < rest.length; i++) assert.ok(rest[i - 1].downloads >= rest[i].downloads);
});

test("every sort is a total order: walking small pages lists every entry once", async () => {
  const orders = {
    downloads: (a, b) => a.downloads >= b.downloads,
    updated: (a, b) => Date.parse(a.updatedAt) >= Date.parse(b.updatedAt),
    name: (a, b) => a.displayName.toLowerCase() <= b.displayName.toLowerCase(),
  };
  for (const sort of ["relevance", "downloads", "updated", "name"]) {
    const items = await walk({ sort }, 3);
    assert.equal(items.length, total, sort);
    assert.equal(new Set(ids({ items })).size, total, `${sort}: no entry twice`);
    if (orders[sort]) for (let i = 1; i < items.length; i++) assert.ok(orders[sort](items[i - 1], items[i]), `${sort}: ${items[i - 1].id} before ${items[i].id}`);
  }
});

test("pages: pageSize defaults to 20 and is capped at 50; nextPage only when there are more", async () => {
  const first = await searchFor({});
  assert.equal(first.page, 1);
  assert.equal(first.pageSize, 20);
  assert.equal(first.total, total);
  assert.equal((await searchFor({ pageSize: 500 })).pageSize, 50);

  const pageSize = 5;
  const lastPage = Math.ceil(total / pageSize);
  for (let page = 1; page <= lastPage; page++) {
    const result = await searchFor({ page, pageSize });
    assert.equal(result.nextPage, page < lastPage ? page + 1 : undefined);
    assert.equal(result.items.length, page < lastPage ? pageSize : total - pageSize * (lastPage - 1));
  }
  const past = await searchFor({ page: lastPage + 1, pageSize });
  assert.deepEqual([past.items, past.nextPage, past.total], [[], undefined, total]);
});

test("filters: category, publisher and a compatible version that isn't yanked", async () => {
  const themes = (await searchFor({ category: "themes", pageSize: 50 })).items;
  assert.ok(themes.every((item) => item.categories.includes("themes")));
  assert.ok([FORK, "muon-samples.paper-theme"].every((id) => ids({ items: themes }).includes(id)));
  assert.deepEqual(ids(await searchFor({ publisher: "acme" })), [FORK]);
  assert.equal((await searchFor({ publisher: "nobody" })).total, 0);
  // 1.0.0 runs on 0.3 but is yanked, and 2.0.0 needs Muon 9.
  assert.ok(!ids(await searchFor({ muon: "0.3.0", pageSize: 50 })).includes(FORK));
  assert.deepEqual(ids(await searchFor({ muon: "9.1.0", publisher: "acme" })), [FORK]);
  assert.equal((await searchFor({ muon: "0.0.1" })).total, 0);
});

test("contributes: entries whose offered version adds at least one of the kinds", async () => {
  const index = (await getJson(`${marketplace.url}/index.json`)).body.extensions;
  const adds = (entry, kind) => (entry.versions[0].contributes[kind] ?? 0) > 0;
  const agents = await walk({ contributes: "externalAgents" }, 50);
  assert.ok(ids({ items: agents }).includes("muon-samples.mika"));
  assert.deepEqual(ids({ items: agents }).sort(), index.filter((e) => adds(e, "externalAgents")).map((e) => e.id).sort());

  const either = await walk({ contributes: "externalAgents, themes" }, 50);
  assert.equal(either.length, index.filter((e) => adds(e, "externalAgents") || adds(e, "themes")).length);
  assert.ok(either.length > agents.length);
  assert.equal((await searchFor({ contributes: "noSuchKind" })).total, 0);
  assert.equal((await searchFor({ contributes: "" })).total, total, "empty: no filter");
  // Combined with muon, the version judged is the newest that runs on it.
  assert.deepEqual(ids(await searchFor({ contributes: "themes", publisher: "acme", muon: "9.1.0" })), [FORK]);
});

test("contributesAny judges the version a client would offer", () => {
  const entry = {
    versions: [
      { version: "2.0.0", engines: { muon: ">=9.0.0" }, contributes: { externalAgents: 1 } },
      { version: "1.0.0", engines: { muon: "*" }, contributes: { themes: 1 } },
    ],
  };
  assert.deepEqual(parseKinds(" themes,,externalAgents "), ["themes", "externalAgents"]);
  assert.ok(contributesAny(entry, ["externalAgents"]), "the newest, without muon");
  assert.ok(!contributesAny(entry, ["externalAgents"], "0.3.0"));
  assert.ok(contributesAny(entry, ["themes", "panels"], "0.3.0"));
  assert.ok(contributesAny(entry, []));
});

test("items are index.json entries, without yanked versions", async () => {
  const [item] = (await searchFor({ publisher: "acme" })).items;
  assert.deepEqual(item.versions.map((v) => v.version), ["2.0.0"]);
  const index = (await getJson(`${marketplace.url}/index.json`)).body;
  assert.deepEqual(item, index.extensions.find((entry) => entry.id === FORK));
});

test("bad parameters get 400 bad_request; unknown ones are ignored", async () => {
  for (const params of [{ sort: "stars" }, { page: 0 }, { page: "x" }, { pageSize: 0 }, { pageSize: "-1" }, { muon: "latest" }]) {
    const response = await getJson(`${marketplace.url}/search?${new URLSearchParams(params)}`);
    assert.equal(response.status, 400, JSON.stringify(params));
    assert.equal(response.body.error.code, "bad_request");
  }
  assert.equal((await getJson(`${marketplace.url}/search?stars=5`)).status, 200);
});

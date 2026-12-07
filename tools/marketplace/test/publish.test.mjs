// Publishing, yanking, settings and persistence (docs/marketplace-protocol.md
// §3.6 and §6.7), each test on its own temp data dir.

import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";

import { LIMITS } from "../../mock-marketplace/lib/protocol.mjs";
import { writeTarGz } from "../../mock-marketplace/lib/tar.mjs";
import { packSkills } from "../../mock-marketplace/pack.mjs";
import { getJson, paperThemePackage, post, startTestServer, tempDataDir } from "./helpers.mjs";

const ID = "acme.paper";
const acmePaper = (version) => (manifest) => ({ ...manifest, id: ID, version, publisher: { displayName: "Acme" } });

/** A server on a fresh data dir for the test; stopped and deleted afterwards. */
async function withServer(t, options = {}) {
  const temp = tempDataDir();
  const marketplace = await startTestServer({ dataDir: temp.dataDir, ...options });
  t.after(async () => {
    await marketplace.close();
    temp.remove();
  });
  return marketplace;
}

const publishPaper = (marketplace, version, options) => post(marketplace, "publish", paperThemePackage(acmePaper(version)), options);

test("publishing stores the package and lists it with computed fields", async (t) => {
  const marketplace = await withServer(t);
  const response = await publishPaper(marketplace, "1.0.0");
  assert.equal(response.status, 201);
  const entry = await response.json();
  assert.equal(entry.version, "1.0.0");
  assert.deepEqual(entry.permissions, ["theme"]);
  assert.deepEqual(entry.contributes, { themes: 1 });
  assert.match(entry.sha256, /^[0-9a-f]{64}$/);

  const index = (await getJson(`${marketplace.url}/index.json`)).body;
  const listed = index.extensions.find((e) => e.id === ID);
  assert.deepEqual(listed.versions, [entry]);
  assert.equal(listed.publisher.displayName, "Acme");
  assert.equal(listed.icon, `extensions/${ID}/1.0.0/icon.svg`);
  const archive = Buffer.from(await (await fetch(`${marketplace.url}/${entry.download}`)).arrayBuffer());
  assert.equal(archive.length, entry.size);
});

test("a published skill pack lists its skills, from a plain folder of skills", async (t) => {
  const marketplace = await withServer(t);
  const folder = mkdtempSync(join(tmpdir(), "muon-marketplace-skills-"));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  for (const [name, description] of [
    ["triage", "Sort new issues by area."],
    ["standup", "Summarize yesterday's commits."],
  ]) {
    mkdirSync(join(folder, name));
    writeFileSync(join(folder, name, "SKILL.md"), `---\nname: ${name}\ndescription: ${description}\n---\nSteps.\n`);
  }
  const archive = packSkills(folder, { id: "acme.team-skills" }).archive;
  const response = await post(marketplace, "publish", archive);
  assert.equal(response.status, 201);
  const entry = await response.json();
  assert.deepEqual(entry.skills, [
    { name: "standup", description: "Summarize yesterday's commits." },
    { name: "triage", description: "Sort new issues by area." },
  ]);
  const index = (await getJson(`${marketplace.url}/index.json`)).body;
  const listed = index.extensions.find((e) => e.id === "acme.team-skills");
  assert.deepEqual(listed.categories, ["skills"]);
  assert.deepEqual(listed.versions[0].skills, entry.skills);
  const theme = await (await publishPaper(marketplace, "1.0.0")).json();
  assert.equal(theme.skills, undefined, "only versions with skills list them");
});

test("the token is required, compared exactly, and stored with mode 0600", async (t) => {
  const marketplace = await withServer(t);
  for (const token of [null, "wrong", `${marketplace.token.token}x`]) {
    const response = await publishPaper(marketplace, "1.0.0", { token });
    assert.equal(response.status, 401);
    assert.equal((await response.json()).error.code, "unauthorized");
  }
  assert.equal(statSync(marketplace.token.path).mode & 0o777, 0o600);
  assert.equal(marketplace.token.created, true);
});

test("an invalid package gets 422 with its problems, and nothing is stored", async (t) => {
  const marketplace = await withServer(t);
  const badManifest = writeTarGz([{ path: "muon-extension.json", type: "file", data: Buffer.from(JSON.stringify({ id: "acme.bad" })) }]);
  const nested = writeTarGz([{ path: "folder/muon-extension.json", type: "file", data: Buffer.from("{}") }]);
  for (const body of [badManifest, nested, Buffer.from("not a tgz")]) {
    const response = await post(marketplace, "publish", body);
    assert.equal(response.status, 422);
    const { error } = await response.json();
    assert.equal(error.code, "invalid_package");
    assert.ok(error.problems.length > 0);
  }
  assert.equal((await getJson(`${marketplace.url}/index.json`)).body.extensions.length, 0);
});

test("a package over 20 MB gets 413", async (t) => {
  const marketplace = await withServer(t);
  const response = await post(marketplace, "publish", Buffer.alloc(LIMITS.archiveBytes + 1));
  assert.equal(response.status, 413);
  assert.equal((await response.json()).error.code, "payload_too_large");
});

test("publishing a version again gets 409; published versions never change", async (t) => {
  const marketplace = await withServer(t);
  assert.equal((await publishPaper(marketplace, "1.0.0")).status, 201);
  const again = await publishPaper(marketplace, "1.0.0");
  assert.equal(again.status, 409);
  assert.equal((await again.json()).error.code, "conflict");
});

test("yanked versions leave index.json and search, stay in the document, and keep their files", async (t) => {
  const marketplace = await withServer(t);
  await publishPaper(marketplace, "1.0.0");
  const newest = await (await publishPaper(marketplace, "1.1.0")).json();

  const yank = await post(marketplace, `extensions/${ID}/1.1.0/yank`, JSON.stringify({ reason: "broke dark mode" }));
  assert.equal(yank.status, 200);
  assert.equal((await yank.json()).yanked, true);

  const listed = (await getJson(`${marketplace.url}/index.json`)).body.extensions[0];
  assert.deepEqual(listed.versions.map((v) => v.version), ["1.0.0"]);
  assert.deepEqual((await getJson(`${marketplace.url}/search?q=paper`)).body.items, [listed]);
  const document = (await getJson(`${marketplace.url}/extensions/${ID}`)).body;
  assert.deepEqual(document.versions.map((v) => [v.version, v.yanked ?? false]), [["1.1.0", true], ["1.0.0", false]]);
  assert.equal((await fetch(`${marketplace.url}/${newest.download}`)).status, 200);

  // With every version yanked, the extension leaves the index but keeps its document.
  await post(marketplace, `extensions/${ID}/1.0.0/yank`);
  assert.deepEqual((await getJson(`${marketplace.url}/index.json`)).body.extensions, []);
  assert.equal((await getJson(`${marketplace.url}/search?q=paper`)).body.total, 0);
  assert.equal((await getJson(`${marketplace.url}/extensions/${ID}`)).status, 200);
  assert.equal((await getJson(`${marketplace.url}/extensions/${ID}/index.json`)).status, 404);

  for (const version of ["1.0.0", "1.1.0"]) assert.equal((await post(marketplace, `extensions/${ID}/${version}/unyank`)).status, 200);
  const restored = (await getJson(`${marketplace.url}/index.json`)).body.extensions[0];
  assert.deepEqual(restored.versions, (await getJson(`${marketplace.url}/extensions/${ID}`)).body.versions);
  assert.ok(restored.versions.every((v) => v.yanked === undefined));
});

test("yanking needs the token and a published version", async (t) => {
  const marketplace = await withServer(t);
  await publishPaper(marketplace, "1.0.0");
  assert.equal((await post(marketplace, `extensions/${ID}/1.0.0/yank`, undefined, { token: null })).status, 401);
  assert.equal((await post(marketplace, `extensions/${ID}/9.9.9/yank`)).status, 404);
  assert.equal((await post(marketplace, `extensions/${ID}/1.0.0/yank`, "{not json")).status, 400);
});

test("featured and verified publishers change through PATCH /marketplace", async (t) => {
  const marketplace = await withServer(t);
  await publishPaper(marketplace, "1.0.0");
  const patch = (body, token = marketplace.token.token) =>
    fetch(`${marketplace.url}/marketplace`, { method: "PATCH", body: JSON.stringify(body), headers: { Authorization: `Bearer ${token}` } });
  assert.equal((await patch({ featured: [ID] }, "wrong")).status, 401);
  assert.equal((await patch({ name: "renamed" })).status, 400);
  assert.equal((await patch({ featured: ["Not An Id"] })).status, 400);
  assert.equal((await patch({ featured: [ID, "acme.unlisted"], verifiedPublishers: ["acme"] })).status, 200);

  const index = (await getJson(`${marketplace.url}/index.json`)).body;
  assert.deepEqual(index.featured, [ID], "ids that aren't listed are left out");
  assert.equal(index.extensions[0].publisher.verified, true);
});

test("import options: publishedAt and the starting download count", async (t) => {
  const marketplace = await withServer(t);
  assert.equal((await publishPaper(marketplace, "1.0.0", { query: "?publishedAt=yesterday" })).status, 400);
  assert.equal((await publishPaper(marketplace, "1.0.0", { query: "?publishedAt=2026-11-20T12:00:00Z&downloads=40" })).status, 201);
  const [entry] = (await getJson(`${marketplace.url}/index.json`)).body.extensions;
  assert.equal(entry.versions[0].publishedAt, "2026-11-20T12:00:00Z");
  assert.equal(entry.downloads, 40);
});

test("downloads count served packages and are saved in batches", async (t) => {
  const marketplace = await withServer(t, { flushDelayMs: 20 });
  const { download } = await (await publishPaper(marketplace, "1.0.0")).json();
  await fetch(`${marketplace.url}/${download}`);
  await fetch(`${marketplace.url}/${download}`, { method: "HEAD" });
  const etag = (await fetch(`${marketplace.url}/${download}`)).headers.get("etag");
  assert.equal((await fetch(`${marketplace.url}/${download}`, { headers: { "If-None-Match": etag } })).status, 304);
  assert.equal((await getJson(`${marketplace.url}/extensions/${ID}`)).body.downloads, 2, "HEAD and 304 aren't downloads");
  await sleep(100);
  const record = JSON.parse(readFileSync(join(marketplace.dataDir, "extensions", `${ID}.json`), "utf8"));
  assert.equal(record.downloads, 2);
});

test("a new server on the same data dir sees the same marketplace", async () => {
  const temp = tempDataDir();
  try {
    const first = await startTestServer({ dataDir: temp.dataDir });
    await publishPaper(first, "1.0.0");
    const { download } = await (await publishPaper(first, "1.1.0")).json();
    await post(first, `extensions/${ID}/1.0.0/yank`);
    await fetch(`${first.url}/${download}`);
    const before = (await getJson(`${first.url}/extensions/${ID}`)).body;
    const index = await (await fetch(`${first.url}/index.json`)).text();
    await first.close();

    const second = await startTestServer({ dataDir: temp.dataDir });
    try {
      assert.equal(second.token.created, false);
      assert.equal(second.token.token, first.token.token);
      assert.deepEqual((await getJson(`${second.url}/extensions/${ID}`)).body, before);
      assert.equal(before.downloads, 1, "saved on close");
      assert.equal(await (await fetch(`${second.url}/index.json`)).text(), index);
    } finally {
      await second.close();
    }
  } finally {
    temp.remove();
  }
});

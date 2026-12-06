// pack, build, validate and the server: run with `pnpm test:marketplace`.

import assert from "node:assert/strict";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import { buildMarketplace } from "../build.mjs";
import { loadSchema, validate } from "../lib/schema.mjs";
import { satisfies } from "../lib/semver.mjs";
import { computePermissions, loadExtension } from "../lib/manifest.mjs";
import { readTarGz, writeTarGz } from "../lib/tar.mjs";
import { packExtension } from "../pack.mjs";
import { startServer } from "../server.mjs";
import { packageReport, validateMarketplace } from "../validate.mjs";

const EXTENSIONS = fileURLToPath(new URL("../extensions/", import.meta.url));
const CATALOG = JSON.parse(readFileSync(fileURLToPath(new URL("../catalog.json", import.meta.url)), "utf8"));
const PAPER_1_0 = join(EXTENSIONS, "muon-samples.paper-theme@1.0.0");

let scratch;
let built;
before(() => {
  scratch = mkdtempSync(join(tmpdir(), "muon-mock-test-"));
  built = buildMarketplace({ extensionsDir: EXTENSIONS, catalog: CATALOG, outDir: join(scratch, "v1") });
});
after(() => rmSync(scratch, { recursive: true, force: true }));

test("packing is deterministic", () => {
  const first = packExtension(PAPER_1_0);
  const second = packExtension(PAPER_1_0);
  assert.equal(first.sha256, second.sha256);
  assert.deepEqual(first.archive, second.archive);
});

test("archives hold the folder's files at the root, with normalized metadata", () => {
  const { entries, problems } = readTarGz(packExtension(PAPER_1_0).archive);
  assert.deepEqual(problems, []);
  const files = entries.filter((e) => e.type === "file").map((e) => e.path);
  assert.ok(files.includes("muon-extension.json"));
  assert.ok(files.includes("icon.svg"));
  assert.ok(entries.every((e) => e.mode === 0o644 || e.mode === 0o755));
});

test("the built index is valid and lists every extension, newest version first", async () => {
  const { index, skipped } = built;
  assert.deepEqual(validate(loadSchema("marketplace-index.schema.json"), index), []);
  assert.equal(index.schemaVersion, 1);
  const paper = index.extensions.find((e) => e.id === "muon-samples.paper-theme");
  assert.deepEqual(paper.versions.map((v) => v.version), ["1.1.0", "1.0.0"]);
  assert.deepEqual(paper.versions[0].permissions, ["theme"]);
  assert.deepEqual(paper.versions[0].contributes, { themes: 1 });
  assert.match(paper.icon, /^extensions\/muon-samples\.paper-theme\/1\.1\.0\/icon\.svg$/);
  const guardrails = index.extensions.find((e) => e.id === "muon-samples.guardrails");
  assert.deepEqual(guardrails.versions[0].permissions, ["commandHooks:PreToolUse", "settings", "shell:hooks.PreToolUse"]);
  assert.ok(skipped.some((line) => line.startsWith("muon-samples.claude-code-plugin")));
  assert.deepEqual(await validateMarketplace(join(scratch, "v1")), []);
});

test("build fails on an invalid manifest", () => {
  const extensionsDir = mkdtempSync(join(scratch, "bad-"));
  const folder = join(extensionsDir, "muon-samples.paper-theme@1.0.0");
  cpSync(PAPER_1_0, folder, { recursive: true });
  const manifestPath = join(folder, "muon-extension.json");
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
  manifest.colour = "typo";
  writeFileSync(manifestPath, JSON.stringify(manifest));
  assert.throws(
    () => buildMarketplace({ extensionsDir, catalog: {}, outDir: join(extensionsDir, "out") }),
    /colour: unknown field/,
  );
});

test("team extensions pack, with their presets and team as permissions", () => {
  const example = fileURLToPath(new URL("../../../docs/examples/team-extension/", import.meta.url));
  const loaded = loadExtension(example);
  assert.deepEqual(loaded.problems, []);
  assert.deepEqual(computePermissions(loaded.manifest, () => Buffer.from("")), ["sharingPresets", "team:acme"]);

  const folder = mkdtempSync(join(scratch, "team-"));
  cpSync(example, folder, { recursive: true });
  const manifestPath = join(folder, "muon-extension.json");
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
  manifest.contributes.sharingPresets[0].floor = "fullAuto";
  manifest.contributes.teams[0].servers[0].hostKey = "c2hvcnQ";
  manifest.contributes.teams[0].presets = ["missing"];
  writeFileSync(manifestPath, JSON.stringify(manifest));
  const schemaProblems = loadExtension(folder).problems.join("\n");
  assert.match(schemaProblems, /sharingPresets\[0\]\.floor/);
  assert.match(schemaProblems, /hostKey/);
  manifest.contributes.sharingPresets[0].floor = "ask";
  manifest.contributes.teams[0].servers[0].hostKey = Buffer.alloc(16).toString("base64url").padEnd(43, "A");
  writeFileSync(manifestPath, JSON.stringify(manifest));
  const problems = loadExtension(folder).problems.join("\n");
  assert.match(problems, /teams\[0\]\.presets\[0\]: "missing" isn't one of this extension's sharingPresets/);
});

test("runner profiles pack as a permission, and their presets and budgets are checked", () => {
  // The bundled profiles, under a publisher's own id: "muon." is reserved for the app.
  const bundled = fileURLToPath(new URL("../../../src-tauri/resources/extensions/muon.runners/", import.meta.url));
  const folder = mkdtempSync(join(scratch, "runners-"));
  cpSync(bundled, folder, { recursive: true });
  const manifestPath = join(folder, "muon-extension.json");
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
  manifest.id = "acme.runners";
  writeFileSync(manifestPath, JSON.stringify(manifest));
  const loaded = loadExtension(folder);
  assert.deepEqual(loaded.problems, []);
  assert.deepEqual(computePermissions(loaded.manifest, () => Buffer.from("")), ["runnerProfiles"]);

  manifest.contributes.runnerProfiles[1].dailyBudget = 5;
  manifest.contributes.runnerProfiles[2].sharingPreset = "missing";
  manifest.contributes.runnerProfiles[2].id = "personal";
  writeFileSync(manifestPath, JSON.stringify(manifest));
  const problems = loadExtension(folder).problems.join("\n");
  assert.match(problems, /runnerProfiles\[1\]\.dailyBudget: only applies/);
  assert.match(problems, /runnerProfiles\[2\]\.sharingPreset: "missing"/);
  assert.match(problems, /runnerProfiles\[2\]\.id: used twice/);
});

test("validate catches a tampered package and an unsafe archive", async () => {
  const root = join(scratch, "tampered");
  cpSync(join(scratch, "v1"), root, { recursive: true });
  const archivePath = join(root, "extensions/muon-samples.fetch/1.0.0/muon-samples.fetch-1.0.0.tgz");
  const tampered = packExtension(join(EXTENSIONS, "muon-samples.git-commands@1.0.0")).archive;
  writeFileSync(archivePath, tampered);
  const problems = await validateMarketplace(root);
  assert.ok(problems.some((p) => p.includes("sha256 mismatch")), problems.join("\n"));
  assert.ok(problems.some((p) => p.includes("differs from the one in the package")), problems.join("\n"));

  const escaping = writeTarGz([{ path: "../evil.sh", type: "file", data: Buffer.from("x") }]);
  assert.match(packageReport(escaping).problems[0], /escapes the archive root/);
});

test("the server sends ETags, honours If-None-Match, and serves a bad sha with --fail", async () => {
  const server = await startServer({ root: scratch, port: 0, failId: "muon-samples.fetch" });
  const base = `http://127.0.0.1:${server.address().port}`;
  try {
    const first = await fetch(`${base}/v1/index.json`);
    assert.equal(first.status, 200);
    assert.equal(first.headers.get("cache-control"), "public, max-age=300");
    const etag = first.headers.get("etag");
    const again = await fetch(`${base}/v1/index.json`, { headers: { "If-None-Match": etag } });
    assert.equal(again.status, 304);

    const missing = await fetch(`${base}/v1/nothing.json`);
    assert.equal(missing.status, 404);
    assert.equal((await missing.json()).error.code, "not_found");

    const problems = await validateMarketplace(`${base}/v1`);
    assert.ok(problems.some((p) => p.startsWith("muon-samples.fetch 1.0.0: sha256 mismatch")), problems.join("\n"));
  } finally {
    server.close();
  }
});

test("semver ranges", () => {
  assert.ok(satisfies("0.1.0", ">=0.1.0"));
  assert.ok(!satisfies("0.4.0", ">=0.2.0 <0.4.0"));
  assert.ok(satisfies("0.2.9", "^0.2.3"));
  assert.ok(!satisfies("0.3.0", "^0.2.3"));
  assert.ok(satisfies("9.9.9", "*"));
});

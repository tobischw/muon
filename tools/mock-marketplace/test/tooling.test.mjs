// pack, build, validate and the server: run with `pnpm test:marketplace`.

import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import { buildMarketplace } from "../build.mjs";
import { loadSchema, validate } from "../lib/schema.mjs";
import { satisfies } from "../lib/semver.mjs";
import { computePermissions, loadExtension } from "../lib/manifest.mjs";
import { parseSkillMd } from "../lib/skills.mjs";
import { readTarGz, writeTarGz } from "../lib/tar.mjs";
import { packExtension, packSkills, versionEntry } from "../pack.mjs";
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

test("when clauses, menus, / names and thread marks are checked as Muon checks them", () => {
  const cases = JSON.parse(readFileSync(fileURLToPath(new URL("../../../docs/schemas/when-clauses.json", import.meta.url)), "utf8"));
  const schema = loadSchema("muon-extension.schema.json");
  const whenProblems = (when) => validate(schema.$defs.when, when);
  for (const when of cases.valid) assert.deepEqual(whenProblems(when), [], when);
  for (const when of cases.invalid) assert.notDeepEqual(whenProblems(when), [], when);

  const folder = mkdtempSync(join(scratch, "menus-"));
  cpSync(join(EXTENSIONS, "muon-samples.thread-tidy@1.0.0"), folder, { recursive: true });
  const manifestPath = join(folder, "muon-extension.json");
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
  manifest.contributes.menus.thread[0].command = "missing";
  manifest.contributes.threadMarks.push({ ...manifest.contributes.threadMarks[0] });
  manifest.contributes.commands[0].slash = "file";
  writeFileSync(manifestPath, JSON.stringify(manifest));
  const problems = loadExtension(folder).problems.join("\n");
  assert.match(problems, /menus\.thread\[0\]\.command: no command "missing"/);
  assert.match(problems, /threadMarks\[1\]\.id: used twice/);
  assert.match(problems, /commands\[0\]\.slash: only prompt commands go under \//);

  manifest.contributes.menus.thread[0] = { command: "fileThread", when: "thread.status == 'idle'" };
  writeFileSync(manifestPath, JSON.stringify(manifest));
  assert.match(loadExtension(folder).problems.join("\n"), /menus\.thread\[0\]\.when/);
});

/** A folder with `skills`, each `[name, SKILL.md text]`. */
function skillsFolder(prefix, skills, under = "") {
  const folder = mkdtempSync(join(scratch, prefix));
  for (const [name, text] of skills) {
    mkdirSync(join(folder, under, name), { recursive: true });
    writeFileSync(join(folder, under, name, "SKILL.md"), text);
  }
  return folder;
}

const skillMd = (name, description) => `---\nname: ${name}\ndescription: ${description}\n---\n\nSteps.\n`;

test("a folder of skills packs into a valid skill pack, listing its skills", () => {
  const folder = skillsFolder("pack-", [
    ["triage", skillMd("triage", "Sort new issues by area and urgency.")],
    ["standup", "---\nname: standup\ndescription: >-\n  Summarize yesterday's commits\n  for a standup.\n---\nSteps."],
  ]);
  mkdirSync(join(folder, "triage", "scripts"));
  writeFileSync(join(folder, "triage", "scripts", "labels.sh"), "gh label list\n");
  const packed = packSkills(folder, { id: "acme.team-skills", version: "0.2.0" });
  const manifest = JSON.parse(readFileSync(join(folder, "muon-extension.json"), "utf8"));
  assert.deepEqual(Object.keys(manifest.contributes), ["skills"]);
  assert.deepEqual(manifest.contributes.skills, ["standup", "triage"]);
  assert.deepEqual(manifest.categories, ["skills"]);
  assert.equal(manifest.displayName, "Team skills");
  assert.equal(manifest.version, "0.2.0");
  assert.equal(manifest.description, "Skills: standup and triage.");
  assert.match(readFileSync(join(folder, "README.md"), "utf8"), /\| `\/triage` \| Sort new issues by area and urgency\. \|/);

  const entry = versionEntry(packed, "2026-12-06T12:00:00Z");
  assert.deepEqual(entry.skills, [
    { name: "standup", description: "Summarize yesterday's commits for a standup." },
    { name: "triage", description: "Sort new issues by area and urgency." },
  ]);
  assert.deepEqual(entry.permissions, ["skills", "skills:scripts"], "a skill bundles labels.sh");
  assert.deepEqual(entry.contributes, { skills: 2 });
  const report = packageReport(packed.archive);
  assert.deepEqual(report.problems, []);
  assert.deepEqual(report.skills, entry.skills);
  assert.ok(readTarGz(packed.archive).entries.some((e) => e.path === "triage/scripts/labels.sh"));

  // Packing again keeps what the author changed in the manifest, and the README they wrote.
  manifest.displayName = "Acme team";
  writeFileSync(join(folder, "muon-extension.json"), JSON.stringify(manifest));
  writeFileSync(join(folder, "README.md"), "# Mine\n");
  packSkills(folder, { version: "0.3.0" });
  const again = JSON.parse(readFileSync(join(folder, "muon-extension.json"), "utf8"));
  assert.equal(again.displayName, "Acme team");
  assert.equal(again.version, "0.3.0");
  assert.equal(readFileSync(join(folder, "README.md"), "utf8"), "# Mine\n");
});

test("a skill pack reads skills/ like a Claude Code plugin, and refuses skills Muon can't list", () => {
  const nested = skillsFolder("nested-", [["lint", skillMd("lint", "Run the linters.")]], "skills");
  const packed = packSkills(nested, { id: "acme.lint" });
  assert.deepEqual(packed.manifest.contributes.skills, ["skills/lint"]);
  assert.deepEqual(packed.permissions, ["skills"], "instructions alone");
  assert.deepEqual(packed.skills, [{ name: "lint", description: "Run the linters." }]);

  const nameless = skillsFolder("nameless-", [["x", "---\nname: x\n---\nNo description."]]);
  assert.throws(() => packSkills(nameless, { id: "acme.x" }), /x\/SKILL\.md needs a name and a description/);
  assert.throws(() => packSkills(skillsFolder("empty-", []), { id: "acme.x" }), /has no skill folders/);
  assert.throws(() => packSkills(skillsFolder("noid-", [["a", skillMd("a", "A.")]]), {}), /--id/);

  // Two folders can't give the same skill name, as Muon refuses on install.
  const twice = skillsFolder("twice-", [
    ["a", skillMd("same", "A.")],
    ["b", skillMd("same", "B.")],
  ]);
  assert.throws(() => packSkills(twice, { id: "acme.twice" }), /another skill is also named "same"/);
});

test("SKILL.md frontmatter reads as Muon reads it", () => {
  assert.deepEqual(parseSkillMd('---\nname: "fix-issue"\ndescription: |\n  Line one\n  line two\nallowed-tools:\n  - Read\n---\nBody'), {
    name: "fix-issue",
    description: "Line one\nline two",
  });
  assert.deepEqual(parseSkillMd("No frontmatter"), { name: null, description: null });
});

test("the sample skill pack lists its skills in the index", () => {
  const kit = built.index.extensions.find((e) => e.id === "muon-samples.release-kit");
  assert.deepEqual(
    kit.versions[0].skills.map((s) => s.name),
    ["bump-version", "changelog-entry", "pr-description"],
  );
  assert.deepEqual(kit.categories, ["skills"]);
  assert.deepEqual(kit.versions[0].permissions, ["skills", "skills:scripts"]);
  const review = built.index.extensions.find((e) => e.id === "muon-samples.review-skills");
  assert.equal(review.versions[0].skills.length, 3);
  const paper = built.index.extensions.find((e) => e.id === "muon-samples.paper-theme");
  assert.equal(paper.versions[0].skills, undefined, "only versions with skills list them");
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

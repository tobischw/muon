// Demos without scripts: their manifests and the files they name.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";

import { loadSchema, validate } from "../../lib/schema.mjs";
import { assertManifestFilesExist, assertSettingsDeclared, bundledDir, extensionDir, readBundledManifest, readManifest } from "./helpers.mjs";

const PROVIDER_APIS = new Set(["anthropic-messages", "openai-responses", "openai-chat", "gemini", "bedrock"]);

function frontmatter(file) {
  const match = fs.readFileSync(file, "utf8").match(/^---\n([\s\S]*?)\n---\n/);
  assert.ok(match, `${file} has frontmatter`);
  return Object.fromEntries(match[1].split("\n").map((line) => line.split(/:\s(.*)/s).slice(0, 2)));
}

test("every demo manifest has the basics", () => {
  for (const name of ["format-on-edit", "guardrails", "test-gate", "session-notes", "local-models"]) {
    const m = readManifest(name);
    assert.equal(m.manifestVersion, 1);
    assert.equal(m.id, `muon-samples.${name}`);
    assert.equal(m.version, "1.0.0");
    assert.equal(m.engines.muon, ">=0.1.0");
    assert.ok(m.displayName.length <= 40, `${name} displayName`);
    assert.ok(m.description.length <= 200, `${name} description`);
    assert.match(m.icon, /^lucide:[a-z0-9-]+$/);
    assert.ok(m.categories.length >= 1 && m.categories.length <= 3);
    assert.match(fs.readFileSync(path.join(extensionDir(name), "README.md"), "utf8"), /## Try it \(30 seconds\)/);
  }
});

test("built in: Web research, PR helper and Cost guard ship with Muon and supersede their samples", () => {
  for (const name of ["web-research", "pr-helper", "cost-guard"]) {
    const m = readBundledManifest(name);
    assert.equal(m.id, `muon.${name}`);
    assert.equal(m.publisher.displayName, "Muon");
    assert.ok(m.supersedes.includes(`muon-samples.${name}`), name);
    assert.ok(!fs.existsSync(extensionDir(name)), `the muon-samples.${name} copy is gone from the marketplace`);
    assert.ok(fs.existsSync(path.join(bundledDir(name), "README.md")), `${name}: README.md`);
  }
});

test("web-research: provider web search and fetch, the pinned fetch MCP server where they're missing, and a skill", () => {
  const { mcpServers, providerTools, settings, skills } = readBundledManifest("web-research").contributes;
  assert.deepEqual(skills, ["skills/web-research"]);
  assert.deepEqual(
    providerTools.map((tool) => tool.name),
    ["webSearch", "webFetch"],
  );
  const keys = new Set(settings.map((s) => s.key));
  for (const tool of providerTools) {
    for (const key of [tool.maxUses, tool.allowedDomains, tool.blockedDomains]) assert.ok(keys.has(key), key);
  }
  const { args, ...fetch } = mcpServers.fetch;
  // Reading a URL reaches the network, so `fetch` asks like any such tool.
  assert.deepEqual(fetch, {
    command: "uvx",
    requires: ["uvx"],
    timeoutSeconds: 60,
    unlessProviderTool: "webFetch",
  });
  assert.match(args[0], /^mcp-server-fetch@\d{4}\.\d+\.\d+$/, "a pinned release");
  const meta = frontmatter(path.join(bundledDir("web-research"), "skills/web-research/SKILL.md"));
  assert.equal(meta.name, "web-research");
  assert.ok(meta.description.length > 20);
});

test("local-models: provider files in the docs/providers.md format", () => {
  assertManifestFilesExist(assert, "local-models");
  assertSettingsDeclared(assert, "local-models", "localModels");
  const manifest = readManifest("local-models");
  const settings = new Set(manifest.contributes.settings.map((s) => s.key));
  const ids = [];
  for (const rel of manifest.contributes.providers) {
    const provider = JSON.parse(fs.readFileSync(path.join(extensionDir("local-models"), rel), "utf8"));
    ids.push(provider.id);
    assert.match(provider.id, /^[a-z0-9._-]+$/);
    assert.ok(provider.name);
    assert.ok(PROVIDER_APIS.has(provider.api), `${rel} api`);
    assert.equal(provider.auth, null, `${rel} needs no key`);
    const [, key] = provider.baseUrl.match(/^\$\{setting:([^}]+)\}\/v1$/) ?? [];
    assert.ok(settings.has(key), `${rel} baseUrl uses a declared setting`);
    for (const hint of provider.modelHints ?? []) assert.equal(typeof hint.match, "string");
  }
  assert.deepEqual(ids, ["ollama", "lmstudio"]);
  // The models panel is the code tier's; ticket-board.test.mjs and cost-guard.test.mjs cover that tier.
  assert.deepEqual(manifest.contributes.panels.map((p) => p.id), ["models"]);
});

test("pr-helper: Open PR and Create branch prompts, a composer button and two gh/git shell commands", () => {
  const { commands, composerActions, panels } = readBundledManifest("pr-helper").contributes;
  assert.ok(fs.existsSync(path.join(bundledDir("pr-helper"), panels[0].entry)));
  const byId = Object.fromEntries(commands.map((c) => [c.id, c]));
  assert.match(byId.openPr.prompt, /gh pr create/);
  // Without gh, or signed out, each says how to fix it rather than failing obscurely.
  assert.match(byId.openPr.prompt, /brew install gh.*gh auth login/s);
  assert.match(byId.prStatus.shell, /^command -v gh .*brew install gh.*gh auth status .*gh auth login.*; gh pr checks/);
  // Pushes go to the named branch the thread tracks, never to a new `muon/` branch on origin.
  assert.match(byId.pushBranch.shell, /@\{u\}.*Create branch.*git push "\$\{up%%\/\*\}" "HEAD:refs\/heads\/\$\{up#\*\/\}"$/s);
  assert.equal(byId.pushBranch.confirm, true);
  // The agent names the branch after the thread and asks before pushing it.
  for (const id of ["openPr", "createBranch"]) {
    assert.match(byId[id].prompt, /\{\{thread\.title\}\}/, id);
    assert.match(byId[id].prompt, /git push -u origin HEAD:refs\/heads\/<name>/, id);
    assert.match(byId[id].prompt, /Never force-push/, id);
  }
  assert.match(byId.openPr.prompt, /gh pr create --base <base> --head <name>/);
  assert.match(byId.createBranch.prompt, /ask_user/);
  for (const c of commands) assert.equal(["shell", "prompt", "panel", "code"].filter((k) => k in c).length, 1, `${c.id} has one action`);
  assert.deepEqual(composerActions, [{ command: "openPr" }]);
});

test("mika: an A2A agent at the local Mika server, with the server's avatar", () => {
  const manifest = readManifest("mika");
  const [agent] = manifest.contributes.externalAgents;
  assert.equal(agent.protocol, "a2a");
  assert.equal(agent.url, "http://localhost:4747/a2a");
  assert.equal(agent.agentCardUrl, "http://localhost:4747/.well-known/agent-card.json");
  const avatar = fs.readFileSync(new URL("../../../mika/avatar.png", import.meta.url));
  assert.deepEqual(fs.readFileSync(path.join(extensionDir("mika"), agent.icon)), avatar, "mika.png is a copy of tools/mika/avatar.png");
  assert.match(fs.readFileSync(path.join(extensionDir("mika"), "README.md"), "utf8"), /## Try it \(30 seconds\)/);
});

test("layouts: six profiles that match the manifest and layout schemas, Threads only in the sidebar", () => {
  const manifest = readBundledManifest("layouts");
  assert.deepEqual(validate(loadSchema("muon-extension.schema.json"), manifest), []);
  const profiles = manifest.contributes.layoutProfiles;
  assert.deepEqual(
    profiles.map((p) => p.id),
    ["website", "game", "backend", "review", "writing", "agents"],
  );
  const spec = loadSchema("layout-spec.schema.json");
  for (const p of profiles) assert.deepEqual(validate(spec, p.spec), [], p.id);
  assert.notDeepEqual(validate(spec, { main: { panels: ["thread", "threads"] } }), [], "Threads can't leave the sidebar");
});

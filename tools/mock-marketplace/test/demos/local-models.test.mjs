import assert from "node:assert/strict";
import path from "node:path";
import test from "node:test";
import { pathToFileURL } from "node:url";

import { loadSchema, validate } from "../../lib/schema.mjs";
import { bundledDir, readBundledManifest } from "./helpers.mjs";

// Built into Muon as muon.local-models.
const stats = await import(pathToFileURL(path.join(bundledDir("local-models"), "stats.js")).href);

const call = (model, fields = {}) => ({
  at: 0,
  model,
  durationMs: 1000,
  usage: { inputTokens: 100, outputTokens: 50, cacheReadTokens: 0 },
  error: null,
  ...fields,
});

test("manifest: a project panel that reads local models and supersedes the sample", () => {
  const m = readBundledManifest("local-models");
  assert.equal(m.id, "muon.local-models");
  assert.equal(m.publisher.displayName, "Muon");
  assert.deepEqual(m.supersedes, ["muon-samples.local-models"]);
  assert.equal(m.main, "main.html");
  assert.equal(m.activation, "startup");
  assert.deepEqual(m.permissions, ["agents:read", "network:http://localhost:11434"]);
  assert.deepEqual(m.contributes.panels.map((p) => p.id), ["stats"]);
  assert.equal(m.contributes.panels[0].scope, "project");
  assert.ok(m.contributes.settings.every((s) => s.key.startsWith("localModels.")));
  assert.deepEqual(validate(loadSchema("muon-extension.schema.json"), m), []);
});

test("books and reports model calls", () => {
  const log = stats.emptyLog();
  assert.equal(stats.recordCall(log, call("ollama:qwen3-coder:30b")), true);
  assert.equal(stats.recentCalls(log).length, 1);
  assert.equal(stats.recentCalls(log, 1)[0].model, "ollama:qwen3-coder:30b");
});

test("totals count only successful calls", () => {
  const calls = [
    call("ollama:qwen3-coder:30b"),
    call("ollama:qwen3-coder:30b", { error: "the server said no" }),
    call("ollama:qwen3-coder:30b", { durationMs: 3000, usage: { inputTokens: 200, outputTokens: 100, cacheReadTokens: 10 } }),
  ];
  const sum = stats.totals(calls);
  assert.equal(sum.count, 2);
  assert.equal(sum.failures, 1);
  assert.equal(sum.inputTokens, 300);
  assert.equal(sum.outputTokens, 150);
  assert.equal(sum.durationMs, 4000);
});

test("model stats give an average time and a rate", () => {
  const calls = [
    call("ollama:qwen3-coder:30b", { durationMs: 1000, usage: { inputTokens: 100, outputTokens: 50, cacheReadTokens: 0 } }),
    call("ollama:qwen3-coder:30b", { durationMs: 3000, usage: { inputTokens: 200, outputTokens: 150, cacheReadTokens: 0 } }),
  ];
  const s = stats.modelStats(calls, "ollama:qwen3-coder:30b");
  assert.equal(s.calls, 2);
  assert.equal(s.avgMs, 2000);
  assert.equal(s.outputTokens, 200);
  assert.equal(s.tokensPerSecond, 50);
});

test("local calls keep only calls of local providers", () => {
  const providers = [
    { id: "ollama", local: true },
    { id: "anthropic", local: false },
  ];
  const calls = [call("ollama:qwen3-coder:30b"), call("anthropic:claude-x")];
  const local = stats.localCalls(calls, providers);
  assert.deepEqual(local.map((c) => c.model), ["ollama:qwen3-coder:30b"]);
});

test("formats durations and tokens plainly", () => {
  assert.equal(stats.formatDuration(0), "0ms");
  assert.equal(stats.formatDuration(450), "450ms");
  assert.equal(stats.formatDuration(1200), "1.2s");
  assert.equal(stats.formatDuration(65_000), "1m 5s");
  assert.equal(stats.formatTokens(1234), "1,234");
  assert.equal(stats.modelName("ollama:qwen3-coder:30b"), "qwen3-coder:30b");
  assert.equal(stats.providerName("ollama:qwen3-coder:30b"), "ollama");
});
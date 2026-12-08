// Local models' bookkeeping, shared by the background page and the panel. Pure: no SDK calls, so
// it's tested with node:test (tools/mock-marketplace/test/demos/local-models.test.mjs).
//
// The engine reports each model call as it happens (a `modelCall` event): the model, how long the
// call took, the tokens it used, and the error when it failed. This module turns those into the
// numbers the panel shows: totals, per-model stats, and a rolling window of recent calls.

/** How many recent calls the panel keeps in memory. */
const RECENT_CALLS = 50;
/** How many calls a model's stats are computed from at most. */
const MAX_CALLS = 500;

/** An empty call log. */
export function emptyLog() {
  return { calls: [] };
}

/** A local calendar day, "2026-12-07". */
export function dayKey(ms) {
  const d = new Date(ms);
  const pad = (n) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** The model name after the provider: "qwen3-coder:30b" from "ollama:qwen3-coder:30b". */
export function modelName(model) {
  return model.slice(model.indexOf(":") + 1);
}

/** The provider part of a qualified model id: "ollama" from "ollama:qwen3-coder:30b". */
export function providerName(model) {
  const at = model.indexOf(":");
  return at < 0 ? model : model.slice(0, at);
}

/** Books one model call; returns true if the log changed. Mutates `log`. */
export function recordCall(log, call) {
  log.calls.push(call);
  if (log.calls.length > MAX_CALLS) {
    log.calls.splice(0, log.calls.length - MAX_CALLS);
    return true;
  }
  return true;
}

/** The most recent calls, newest first, at most `count`. */
export function recentCalls(log, count = RECENT_CALLS) {
  return log.calls.slice(-count).reverse();
}

/** Totals across every call: count, failures, and tokens in, out, cached. */
export function totals(calls) {
  let count = 0;
  let failures = 0;
  let inputTokens = 0;
  let outputTokens = 0;
  let cachedTokens = 0;
  let durationMs = 0;
  for (const call of calls) {
    if (call.error) {
      failures += 1;
      continue;
    }
    count += 1;
    inputTokens += call.usage.inputTokens ?? 0;
    outputTokens += call.usage.outputTokens ?? 0;
    cachedTokens += call.usage.cacheReadTokens ?? 0;
    durationMs += call.durationMs ?? 0;
  }
  return { count, failures, inputTokens, outputTokens, cachedTokens, durationMs };
}

/** Stats for one model: totals plus its average call time and tokens per second. */
export function modelStats(calls, model) {
  const mine = calls.filter((c) => c.model === model);
  const done = mine.filter((c) => !c.error);
  const sum = totals(done);
  const failures = mine.length - done.length;
  const seconds = sum.durationMs / 1000;
  return {
    model,
    calls: mine.length,
    failures,
    inputTokens: sum.inputTokens,
    outputTokens: sum.outputTokens,
    cachedTokens: sum.cachedTokens,
    durationMs: sum.durationMs,
    avgMs: done.length > 0 ? Math.round(sum.durationMs / done.length) : 0,
    tokensPerSecond: seconds > 0 ? Math.round(sum.outputTokens / seconds) : 0,
  };
}

/** Stats for every model seen, most calls first. */
export function statsByModel(calls) {
  const models = [...new Set(calls.map((c) => c.model))];
  return models
    .map((model) => modelStats(calls, model))
    .sort((a, b) => b.calls - a.calls || b.outputTokens - a.outputTokens);
}

/** Calls that used a local model, by the provider's `local` flag. */
export function localCalls(calls, providers) {
  const local = new Set(
    providers.filter((p) => p.local).map((p) => p.id),
  );
  return calls.filter((c) => local.has(providerName(c.model)));
}

/** A human-readable duration: "1.2s", "450ms", "2m 5s". */
export function formatDuration(ms) {
  if (ms <= 0) return "0ms";
  if (ms < 1000) return `${Math.round(ms)}ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)}s`;
  const minutes = Math.floor(ms / 60_000);
  const seconds = Math.round((ms % 60_000) / 1000);
  return seconds > 0 ? `${minutes}m ${seconds}s` : `${minutes}m`;
}

/** A token count with thousands separators. */
export function formatTokens(count) {
  return count.toLocaleString("en-US");
}
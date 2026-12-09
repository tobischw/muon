// The Local models panel: what each local model did, and what Ollama is holding in memory now.
import { muon } from "../../_sdk/muon.js";
import { emptyLog, formatDuration, formatTokens, localCalls, modelStats, recentCalls, statsByModel } from "./stats.js";

const $ = (id) => document.getElementById(id);

/** What Ollama reports for the models it is holding: name -> memory bytes. */
async function readMemory() {
  const base = String((await muon.settings.get("localModels.ollamaUrl")) || "http://localhost:11434").replace(/\/$/, "");
  try {
    const response = await muon.net.fetch(`${base}/api/ps`);
    if (response.status !== 200) return null;
    const { models = [] } = JSON.parse(response.text);
    const memory = new Map();
    for (const model of models) {
      if (model.name && model.size != null) memory.set(model.name, model.size);
    }
    return memory;
  } catch {
    return null;
  }
}

function formatSize(bytes) {
  return bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`;
}

function show(title, detail) {
  $("message").hidden = false;
  $("message").textContent = detail ? `${title} — ${detail}` : title;
  $("list").hidden = true;
  $("memory-section").hidden = true;
}

async function render() {
  const providers = await muon.providers.list();
  const local = providers.filter((p) => p.local);
  if (local.length === 0) {
    return show("No local model providers", "Add a provider whose base URL is on this machine, like Ollama on http://localhost:11434.");
  }

  const log = (await muon.storage.get("log")) ?? emptyLog();
  const calls = localCalls(recentCalls(log, 500), providers);
  if (calls.length === 0) {
    $("message").hidden = true;
    $("empty").hidden = false;
    $("list").hidden = true;
    $("memory-section").hidden = true;
    return;
  }
  $("empty").hidden = true;
  $("list").hidden = false;

  const sum = calls.filter((c) => !c.error);
  const totalTime = sum.reduce((acc, c) => acc + (c.durationMs ?? 0), 0);
  const totalOut = sum.reduce((acc, c) => acc + (c.usage?.outputTokens ?? 0), 0);
  const totalIn = sum.reduce((acc, c) => acc + (c.usage?.inputTokens ?? 0), 0);
  const failures = calls.length - sum.length;

  $("calls").textContent = String(calls.length);
  $("avg").textContent = sum.length > 0 ? formatDuration(totalTime / sum.length) : "–";
  $("tokens").textContent = `${formatTokens(totalOut)} out · ${formatTokens(totalIn)} in`;

  const stats = statsByModel(calls);
  const top = Math.max(...stats.map((s) => s.calls), 0);
  $("rows").replaceChildren(...stats.map((s) => row(s, top)));

  // Memory: ask Ollama what it is holding. Shown only when it answers.
  const memory = await readMemory();
  if (memory && memory.size > 0) {
    $("memory-section").hidden = false;
    $("memory").replaceChildren(...[...memory.entries()].map(([name, size]) => memRow(name, size)));
  } else {
    $("memory-section").hidden = true;
  }
}

/** One model: name and call count on one line, its stats under it. */
function row({ model, calls, failures, avgMs, tokensPerSecond, outputTokens }, top) {
  const el = document.createElement("div");
  el.className = "model";
  const name = document.createElement("span");
  name.className = "m-mono m-text-sm m-truncate";
  name.textContent = model;
  name.title = model;
  const count = document.createElement("span");
  count.className = "m-tabular m-text-sm";
  count.textContent = `${calls} call${calls === 1 ? "" : "s"}`;
  const stats = document.createElement("span");
  stats.className = "stats m-muted m-text-xs m-truncate";
  const parts = [`${formatDuration(avgMs)} avg`, `${formatTokens(tokensPerSecond)} tok/s`, `${formatTokens(outputTokens)} out`];
  if (failures > 0) parts.push(`${failures} failed`);
  stats.textContent = parts.join(" · ");
  const bar = document.createElement("div");
  bar.className = "bar";
  const fill = document.createElement("span");
  fill.style.width = `${top > 0 ? Math.max(2, (calls / top) * 100) : 0}%`;
  bar.append(fill);
  el.append(name, count, stats, bar);
  return el;
}

/** One model Ollama is holding: name and memory on one line. */
function memRow(name, size) {
  const el = document.createElement("div");
  el.className = "mem-row";
  const label = document.createElement("span");
  label.className = "m-mono m-text-sm m-truncate";
  label.textContent = name;
  const amount = document.createElement("span");
  amount.className = "m-tabular m-muted m-text-sm";
  amount.textContent = formatSize(size);
  el.append(label, amount);
  return el;
}

let pending = null;
function renderSoon() {
  pending ??= setTimeout(() => {
    pending = null;
    render().catch((err) => console.error("local models panel:", err));
  }, 400);
}

await muon.ready;
muon.agents.onEvent(renderSoon);
muon.onContext(renderSoon);
await render();
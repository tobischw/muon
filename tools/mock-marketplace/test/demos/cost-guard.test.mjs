import assert from "node:assert/strict";
import path from "node:path";
import test from "node:test";
import { pathToFileURL } from "node:url";

import { bundledDir, readBundledManifest } from "./helpers.mjs";

// Built into Muon as muon.cost-guard.
const spend = await import(pathToFileURL(path.join(bundledDir("cost-guard"), "spend.js")).href);

const DAY = 24 * 60 * 60 * 1000;
const now = new Date(2026, 11, 5, 15, 0).getTime();
const agent = (id, costUsd, fields = {}) => ({ id, parentId: null, status: "working", model: "anthropic:claude-x", startedAt: now, costUsd, ...fields });

test("books new spend on the day it happened", () => {
  const ledger = spend.emptyLedger();
  // First sight: everything so far goes on the day the agent started.
  assert.equal(spend.recordSpend(ledger, [agent("old", 2, { startedAt: now - 2 * DAY }), agent("t1", 1)], now), true);
  assert.equal(spend.spentOn(ledger, [spend.dayKey(now)]), 1);
  assert.equal(spend.spentOn(ledger, spend.lastDays(now, 7)), 3);

  // Later: only the increase counts, on today.
  spend.recordSpend(ledger, [agent("old", 2.5), agent("t1", 1.25)], now + 1000);
  assert.equal(spend.spentOn(ledger, [spend.dayKey(now)]), 1.75);
  assert.equal(spend.recordSpend(ledger, [agent("old", 2.5)], now + 2000), false, "nothing new");
  assert.equal(spend.spentOn(ledger, [spend.dayKey(now)], (id) => id === "t1"), 1.25);
});

test("forgets days past the kept window", () => {
  const ledger = spend.emptyLedger();
  spend.recordSpend(ledger, [agent("ancient", 9, { startedAt: now - 60 * DAY })], now);
  assert.deepEqual(Object.keys(ledger.days), []);
  assert.equal(ledger.seen.ancient, 9, "still remembered, so it isn't booked again");
});

test("groups spend by thread and model", () => {
  const rows = spend.spendByThread([
    agent("t1", 1, { title: "One" }),
    agent("s1", 0.5, { parentId: "t1", model: "openai:gpt-x" }),
    agent("s2", 0.25, { parentId: "s1" }),
    agent("t2", 3, { title: "Two" }),
  ]);
  assert.deepEqual(rows.map((r) => [r.thread.id, r.total]), [["t2", 3], ["t1", 1.75]]);
  assert.deepEqual(rows[1].models, { "anthropic:claude-x": 1.25, "openai:gpt-x": 0.5 });
});

test("budget and stopping", () => {
  assert.equal(spend.overBudget(5, 0), false, "0 means no budget");
  assert.equal(spend.overBudget(4.99, 5), false);
  assert.equal(spend.overBudget(5, 5), true);
  const running = spend.runningAgents([agent("a", 0), agent("b", 0, { status: "idle" }), agent("c", 0, { status: "waiting" })]);
  assert.deepEqual(running.map((a) => a.id), ["a", "c"]);
});

test("formats money plainly", () => {
  assert.equal(spend.formatUsd(0), "$0.00");
  assert.equal(spend.formatUsd(0.004), "<$0.01");
  assert.equal(spend.formatUsd(12.345), "$12.35");
  assert.equal(spend.modelName("anthropic:claude-x"), "claude-x");
});

test("manifest: a startup background page that owns the status item, and no budget by default", () => {
  const m = readBundledManifest("cost-guard");
  assert.equal(m.id, "muon.cost-guard");
  assert.deepEqual(m.supersedes, ["muon-samples.cost-guard"]);
  assert.equal(m.contributes.settings.find((s) => s.key === "costGuard.dailyBudgetUsd").default, 0);
  assert.equal(m.contributes.settings.find((s) => s.key === "costGuard.stopOverBudget").default, false);
  assert.equal(m.main, "main.html");
  assert.equal(m.activation, "startup");
  assert.deepEqual(m.permissions, ["agents:read", "agents:control"]);
  assert.equal(m.contributes.statusItems[0].command, "showSpend");
  assert.ok(m.contributes.settings.every((s) => s.key.startsWith("costGuard.")));
});

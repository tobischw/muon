// Cost guard's bookkeeping, shared by the background page and the panel. Pure: no SDK calls, so
// it's tested with node:test (tools/mock-marketplace/test/demos/cost-guard.test.mjs).
//
// Muon reports each agent's spend so far (`costUsd`), not when it was spent. The ledger turns
// that into spend per day: each time it sees an agent, the increase since last time is booked
// on today. An agent seen for the first time is booked on the day it started.

/** Days kept in the ledger; the panel shows today and the last seven days. */
const KEPT_DAYS = 35;
const ACTIVE = new Set(["thinking", "working", "waiting"]);

export function emptyLedger() {
  return { seen: {}, days: {} };
}

/** A local calendar day, "2026-12-05". */
export function dayKey(ms) {
  const d = new Date(ms);
  const pad = (n) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** The last `count` days, newest first, ending with the day of `now`. */
export function lastDays(now, count) {
  return Array.from({ length: count }, (_, i) => {
    const d = new Date(now);
    d.setDate(d.getDate() - i);
    return dayKey(d.getTime());
  });
}

/** Books every agent's new spend; returns true if the ledger changed. Mutates `ledger`. */
export function recordSpend(ledger, agents, now) {
  let changed = false;
  for (const agent of agents) {
    const before = ledger.seen[agent.id];
    const delta = before === undefined ? agent.costUsd : agent.costUsd - before;
    if (before !== agent.costUsd) {
      ledger.seen[agent.id] = agent.costUsd;
      changed = true;
    }
    if (delta <= 0) continue;
    const day = dayKey(before === undefined ? agent.startedAt : now);
    const spent = (ledger.days[day] ??= {});
    spent[agent.id] = (spent[agent.id] ?? 0) + delta;
  }
  const oldest = lastDays(now, KEPT_DAYS).at(-1);
  for (const day of Object.keys(ledger.days)) {
    if (day < oldest) {
      delete ledger.days[day];
      changed = true;
    }
  }
  return changed;
}

/** What was spent on `days`, by the agents `include` accepts (all by default). */
export function spentOn(ledger, days, include = () => true) {
  let total = 0;
  for (const day of days) {
    for (const [agentId, usd] of Object.entries(ledger.days[day] ?? {})) {
      if (include(agentId)) total += usd;
    }
  }
  return total;
}

/** The thread each agent belongs to (its top ancestor). */
export function threadIds(agents) {
  const byId = new Map(agents.map((a) => [a.id, a]));
  const threadOf = (agent) => {
    let current = agent;
    while (current.parentId && byId.has(current.parentId)) current = byId.get(current.parentId);
    return current.id;
  };
  return new Map(agents.map((a) => [a.id, threadOf(a)]));
}

/** Spend per thread (subagents included) and per model, most expensive first. */
export function spendByThread(agents) {
  const threads = threadIds(agents);
  const rows = new Map();
  for (const agent of agents) {
    const threadId = threads.get(agent.id);
    const thread = agents.find((a) => a.id === threadId);
    const row = rows.get(threadId) ?? { thread, total: 0, models: {} };
    row.total += agent.costUsd;
    row.models[agent.model] = (row.models[agent.model] ?? 0) + agent.costUsd;
    rows.set(threadId, row);
  }
  return [...rows.values()].sort((a, b) => b.total - a.total);
}

/** Agents to stop when the budget is reached: everything still running. */
export function runningAgents(agents) {
  return agents.filter((a) => ACTIVE.has(a.status));
}

export function overBudget(spentToday, budget) {
  return budget > 0 && spentToday >= budget;
}

export function formatUsd(usd) {
  if (usd > 0 && usd < 0.01) return "<$0.01";
  return `$${usd.toFixed(2)}`;
}

/** "claude-sonnet-4-5" from "anthropic:claude-sonnet-4-5". */
export function modelName(model) {
  return model.slice(model.indexOf(":") + 1);
}

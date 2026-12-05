// Cost guard's background page: keeps the spend ledger, shows today's total in the title bar,
// and enforces the daily budget (off unless set). The SDK sits two folders up: muon-ext://localhost/_sdk/.
import { muon } from "../../_sdk/muon.js";
import { dayKey, emptyLedger, formatUsd, overBudget, recordSpend, runningAgents, spentOn } from "./spend.js";

const BUDGET = "costGuard.dailyBudgetUsd";
const STOP = "costGuard.stopOverBudget";

await muon.ready;
const ledger = (await muon.storage.get("ledger")) ?? emptyLedger();
/** The day the budget warning was last shown, so it shows once a day. */
let warnedOn = (await muon.storage.get("warnedOn")) ?? null;

async function enforceBudget(today, agents) {
  const budget = Number(await muon.settings.get(BUDGET)) || 0;
  if (!overBudget(today, budget)) return;
  const stopping = (await muon.settings.get(STOP)) === true ? runningAgents(agents) : [];
  await Promise.all(stopping.map((agent) => muon.agents.stop(agent.id).catch(() => {})));
  const day = dayKey(Date.now());
  if (stopping.length === 0 && warnedOn === day) return;
  warnedOn = day;
  await muon.storage.set("warnedOn", day);
  const spent = `Today's spend, ${formatUsd(today)}, reached your ${formatUsd(budget)} budget.`;
  if (stopping.length > 0) {
    const what = stopping.length === 1 ? "1 agent" : `${stopping.length} agents`;
    await muon.ui.toast(`Cost guard stopped ${what}`, { kind: "error", description: spent });
  } else {
    await muon.ui.toast("Over today's budget", { description: spent });
  }
}

async function refresh() {
  const agents = await muon.agents.list();
  const now = Date.now();
  if (recordSpend(ledger, agents, now)) await muon.storage.set("ledger", ledger);
  const today = spentOn(ledger, [dayKey(now)]);
  await muon.ui.setStatus("today", `${formatUsd(today)} today`);
  await enforceBudget(today, agents);
}

// Agents report spend after every step; batch the bursts.
let pending = null;
function refreshSoon() {
  pending ??= setTimeout(() => {
    pending = null;
    refresh().catch((err) => console.error("cost guard:", err));
  }, 300);
}

muon.agents.onEvent(refreshSoon);
muon.settings.onChange((key) => (key === BUDGET || key === STOP) && refreshSoon());
// A command that exists only while this page runs, for when spend runs away.
muon.commands.register({ id: "stopAll", title: "Stop all running agents", category: "Cost guard", icon: "lucide:octagon-x" }, async () => {
  const running = runningAgents(await muon.agents.list());
  await Promise.all(running.map((agent) => muon.agents.stop(agent.id)));
  await muon.ui.toast(running.length === 1 ? "Stopped 1 agent" : `Stopped ${running.length} agents`);
});
await refresh();

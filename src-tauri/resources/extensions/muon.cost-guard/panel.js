// The Spend panel: this project's totals and what each thread cost, live.
import { muon } from "../../_sdk/muon.js";
import { dayKey, emptyLedger, formatUsd, lastDays, modelName, spendByThread, spentOn } from "./spend.js";

const $ = (id) => document.getElementById(id);

async function render() {
  const projectId = muon.context?.projectId;
  const agents = await muon.agents.list(projectId ? { projectId } : {});
  const ledger = (await muon.storage.get("ledger")) ?? emptyLedger();
  const ids = new Set(agents.map((a) => a.id));
  const inProject = (agentId) => ids.has(agentId);
  const now = Date.now();

  $("today").textContent = formatUsd(spentOn(ledger, [dayKey(now)], inProject));
  $("week").textContent = formatUsd(spentOn(ledger, lastDays(now, 7), inProject));
  $("all").textContent = formatUsd(agents.reduce((sum, a) => sum + a.costUsd, 0));

  const budget = Number(await muon.settings.get("costGuard.dailyBudgetUsd")) || 0;
  const spentToday = spentOn(ledger, [dayKey(now)]);
  $("budget").textContent = budget > 0 ? `${formatUsd(spentToday)} of your ${formatUsd(budget)} daily budget spent today, across all projects.` : "No daily budget set.";

  const rows = spendByThread(agents);
  $("empty").hidden = rows.length > 0;
  $("table-frame").hidden = rows.length === 0;
  $("rows").replaceChildren(...rows.map(row));
}

function row({ thread, total, models }) {
  const tr = document.createElement("tr");
  const name = document.createElement("td");
  const label = document.createElement("div");
  label.className = "thread";
  const status = document.createElement("muon-status");
  status.setAttribute("status", thread?.status ?? "idle");
  const title = document.createElement("span");
  title.className = "m-truncate";
  title.textContent = thread?.title ?? "Deleted thread";
  label.append(status, title);
  name.append(label);
  const used = document.createElement("td");
  used.className = "m-muted m-text-sm";
  used.textContent = Object.entries(models)
    .sort((a, b) => b[1] - a[1])
    .map(([model, usd]) => `${modelName(model)} ${formatUsd(usd)}`)
    .join(", ");
  const cost = document.createElement("td");
  cost.className = "cost m-tabular";
  cost.textContent = formatUsd(total);
  tr.append(name, used, cost);
  return tr;
}

let pending = null;
function renderSoon() {
  // After the background page has booked the same event.
  pending ??= setTimeout(() => {
    pending = null;
    render().catch((err) => console.error("spend panel:", err));
  }, 600);
}

await muon.ready;
muon.agents.onEvent(renderSoon);
muon.onContext(renderSoon);
muon.settings.onChange(renderSoon);
await render();

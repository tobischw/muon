# Cost guard

See what your agents spend: today's total in the title bar, a Spend panel per project with each thread's cost by model, and an optional daily budget. Built into Muon and on by default; the budget is off until you set one.

## Using it

- The title bar shows today's spend, e.g. `$1.20 today`. Click it (or ⌘K "Cost guard: Show spend") for the Spend panel: today, the last seven days, all time, and each thread with its models.
- To set a budget, go to Settings → Extensions → Cost guard and set a daily budget in USD. When today's spend across all projects reaches it, you get one warning a day. Turn on "Stop agents over budget" to also stop every running agent.
- ⌘K "Cost guard: Stop all running agents" stops everything at once.

## Settings

| Key | Default | |
|---|---|---|
| `costGuard.dailyBudgetUsd` | `0` | The daily budget in USD. 0 means none. |
| `costGuard.stopOverBudget` | `false` | Also stop running agents when the budget is reached. |

## How it works

- `main.html` runs in the background. It listens to agent events, books the increase of each agent's `costUsd` on today in a ledger kept with `muon.storage`, sets the title-bar status, and checks the budget.
- `panel.html` reads the same ledger and the project's agents.
- `spend.js` holds the bookkeeping, shared by both pages and tested in `tools/mock-marketplace/test/demos/cost-guard.test.mjs`.
- Costs come from the models' list prices; models without a price count as free.

Permissions: `agents:read` (status and cost, never message text) and `agents:control` (to stop agents).

It replaces the `muon-samples.cost-guard` sample. If you installed that, it's turned off; uninstall it from Extensions. Its spend history stays with the sample and goes when you uninstall it.

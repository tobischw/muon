# Spending fewer tokens

Most of what an agent costs is context: the conversation and tool output it re-reads on every request. Muon has a few settings that cut that down, all on by default.

## What helps most

| Setting | Where | Does |
|---|---|---|
| Smart models | Agents + Models | Subagents use smaller models for simple work. See [Smart models and profiles](/docs/models/smart-models). |
| Efficient reads | Agents + Models | Large files open as an outline plus their start; agents then read only the parts they need, and skip re-reading what they already have. |
| Smart compaction | Context | Summarizes older context at good moments, and clears old tool output first. |
| Compact at | Context | The size, 150,000 tokens by default, at which a thread's earlier context is summarized. |
| Prompt cache | Context | How long a conversation stays cached between requests: 5 minutes (default) or 1 hour. |

On one measured history of 36 threads, these changes would have cut spend by about 16–21%, almost all of it from running subagents on smaller models. Threads stay on your model by design, and they're the larger share of what you spend.

## Compaction

When a thread's prompt gets near its limit, older turns are summarized and the agent continues from the summary and the recent turns. Claude compacts on the server. For other models, Muon writes the summary with the provider's fast model. The summary keeps plans, decisions, failed approaches and the task list, word for word. Nothing is deleted from the thread's history.

## The prompt cache

Cached input costs about a tenth of normal input. A 1-hour cache survives longer pauses, but writing to it costs twice the normal input instead of 1.25 times. If you often step away for 10 to 60 minutes mid-thread, the 1-hour cache can be worth it.

## Seeing what you spend

The built-in **Cost guard** extension shows today's spend in the title bar, and a **Spend** panel with what each thread and model cost. It can also hold a daily budget.

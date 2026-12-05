# Model routing (smart models)

Bigger models for the hard parts, cheaper ones for quick, easy or repetitive work, within limits the user sets. Providers declare which of their models are big or small. The engine decides which one each subagent gets, without an extra model call. Turn it off with `agent.smartModels`.

## Tiers, declared by providers

Each provider file sorts its models into three tiers with model id globs, best first within a tier:

```json
"tiers": {
  "frontier": ["claude-fable-*", "claude-opus-*"],
  "standard": ["claude-sonnet-*"],
  "fast": ["claude-haiku-*"]
}
```

- `frontier`: the biggest models, for orchestration and hard reasoning.
- `standard`: the middle, for ordinary implementation and debugging.
- `fast`: cheap and quick, for mechanical work and side calls.

**A model's tier** is the largest tier with a glob it matches. A model that matches none has no tier and is never routed.

**A tier's model** is the newest listed match of the tier's first glob that has one, from the provider's live model list. When ids carry a vendor (OpenRouter's `vendor/model`), only models of the same vendor count, so a thread on `openai/…` never gets an `anthropic/…` subagent.

**Titles.** `fast` also names threads, which replaces `titleModel`. Files that still say `titleModel` keep working: it is read as `tiers.fast` when that is empty.

The built-in providers declare all three tiers:

| Provider | frontier | standard | fast |
|---|---|---|---|
| Anthropic | `claude-fable-*`, `claude-opus-*` | `claude-sonnet-*` | `claude-haiku-*` |
| Bedrock | the same, as `*anthropic.claude-…` | | |
| OpenAI | `gpt-*-astra` | `gpt-*-sol` | `gpt-*-luna`, `gpt-*-terra` |
| Gemini | `gemini-*-carbon*` | `gemini-*-neon*` | `gemini-*-flash-lite*`, `gemini-*-hydrogen*` |
| OpenRouter | each of the above under its vendor | | |

## The user's bounds

Routing never goes past these:

- **The chosen model is the ceiling.** A subagent never gets a model of a larger tier than its parent's, or one whose listed price per token is higher. Work at or above the parent's tier stays on the parent's own model, never the "newest frontier". This rule is used instead of a separate "max tier" setting, because the picker already says what the user is willing to pay for.
- **Same provider.** Routing only picks from the parent model's provider, so it never needs another key.
- **Effort** stays the user's choice. Work on the fast tier drops to low effort, since it is mechanical.
- **Off** (`agent.smartModels: false`): every agent runs on its thread's model, as before, and `task` has no `tier`.

## Who gets which model

- **Threads and forks** stay on the user's model. Orchestration happens there.
- **Subagents** get a tier. `task` takes an optional `tier`: `fast`, `standard`, `frontier` or `auto`, the default. With `auto`, [`engine/routing/heuristics.rs`](../crates/muon-core/src/engine/routing/heuristics.rs) guesses from words in the description, then in the start of the prompt:
  - `fast`: search, find, read, list, summarize, rename, format, boilerplate, explore.
  - `standard`: implement, fix, debug, refactor, review, migrate, investigate.
  - `frontier`: design, architecture, root cause, race, deadlock, security, subtle.
  - When words of several tiers appear, the larger wins. With no signal, it picks `standard`. Below the first level of subagents, a guess never picks `frontier`.
- **Resumed subagents** keep the model they started on. Their history (thinking, cache) belongs to it.
- **Fallback.** When the wanted tier lists no model, the next tier up is tried, as long as it is still below the ceiling. Otherwise the parent's model is used.
- **Internal work:** thread titles and context compaction summaries (for models without server-side compaction) use the fast tier. A project context agent builds on the standard tier and updates from recent changes on the fast tier, both capped by the project's model. Context change detection makes no model call.

The parent's prompt asks it to set `tier`: `fast` for mechanical work, `frontier` only for the genuinely hard parts. The guidance lives in the `task` tool's description, so it is there only when the setting is on.

## Scouts: skim with a cheap model, read with a smart one

With efficient reads (`agent.efficientReads`) and smart models both on, agents also get a `scout` tool, when their provider has a `fast` model under their own. An agent asks a question ("where is tab pinning saved, and what reads it?"); a subagent on the fast tier, titled "Scout: <topic>", searches with read-only tools (grep, glob, outlines, ranged reads) and reports a 1–3 sentence answer plus ranked ranges (`path:start-end — why it matters`). The asking agent then reads only those ranges on its own model. Scouts can't delegate, ask the user or keep a task list; their brief is `SCOUT_GUIDANCE` in `prompt.rs`, and the tool lives in [`engine/scout.rs`](../crates/muon-core/src/engine/scout.rs).

Without a fast tier, or with either setting off, there's no `scout`, and the reading guidance tells agents to grep for names and read outlines themselves.

Efficient reads themselves (`tools/focused.rs`, `tools/outline/`, `tools/reads.rs`): files over 400 lines open as their outline plus the first 80 lines; `read_file` takes `symbol`, `mode: "outline"`, `full` and `force`; a range the model already has from an unchanged file comes back as "unchanged" (reset by compaction); and `edit_file` takes several `edits` at once and, when `old_string` matches more than once, uses the one match inside lines the agent has read.

The model a subagent runs on is its `AgentInfo.options.model`, announced in `Spawned`. The UI shows it on subagent cards and rows when it differs from the thread's model, and prices the subagent's usage with it.

## Not in v1

- **Switching models mid-thread** (for example, using fast after a run of reads and greps, then returning to the user's model). Every switch misses the prompt cache twice, on the way down and on the way back up, and drops the thinking blocks the other model can't read. That loses preserved thinking on the thread that is doing the orchestrating. Subagents get most of the savings with none of this, since each one starts with a fresh history.
- **A per-thread cost budget** that shifts toward cheaper tiers as it is used up. The ceiling rule plus `auto` cover the common case. A budget needs a cost UI first.
- **Tool mix as a signal.** `task` subagents have the same tools as their parent, so it says nothing yet. Scouts are the one read-only kind, and they always run on the fast tier.

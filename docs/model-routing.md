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

**A tier's model** (without a model profile, below) is the newest listed match of the tier's first glob that has one, from the provider's live model list. When ids carry a vendor (OpenRouter's `vendor/model`), only models of the same vendor count, so a thread on `openai/…` never gets an `anthropic/…` subagent.

**Titles.** `fast` also names threads, which replaces `titleModel`. Files that still say `titleModel` keep working: it is read as `tiers.fast` when that is empty.

The built-in providers declare these tiers. Mercury is quick and cheap, so Inception lists it as fast only; a profile can still use it for every tier.

| Provider | frontier | standard | fast |
|---|---|---|---|
| Anthropic | `claude-fable-*`, `claude-opus-*` | `claude-sonnet-*` | `claude-haiku-*` |
| Bedrock | the same, as `*anthropic.claude-…` | | |
| OpenAI | `gpt-*-astra` | `gpt-*-sol` | `gpt-*-luna`, `gpt-*-terra` |
| Gemini | `gemini-*-carbon*` | `gemini-*-neon*` | `gemini-*-flash-lite*`, `gemini-*-hydrogen*` |
| Inception | | | `mercury-3*`, `mercury-2.5*` |
| OpenRouter | each of the above under its vendor | | |

## The user's bounds

Routing never goes past these:

- **The chosen model is the ceiling.** A subagent never gets a model of a larger tier than its parent's, or one whose listed price per token is higher. Without a model profile, work at or above the parent's tier stays on the parent's own model, never the "newest frontier"; with one, the profile picks for the parent's own tier too (below). This rule is used instead of a separate "max tier" setting, because the picker already says what the user is willing to pay for.
- **Same provider, unless a profile says otherwise.** Without a model profile, routing only picks from the parent model's provider, so it never needs another key. A profile may name other providers; see below.
- **Effort** stays the user's choice. Work on the fast tier drops to low effort, since it is mechanical.
- **Off** (`agent.smartModels: false`): every agent runs on its thread's model, as before, and `task` has no `tier`.

## Who gets which model

- **Threads and forks** stay on the user's model. Orchestration happens there.
- **Subagents** get a tier. `task` takes an optional `tier`: `fast`, `standard`, `frontier` or `auto`, the default. With `auto`, [`routing/heuristics.rs`](../crates/muon-harness/src/routing/heuristics.rs) guesses from words in the description, then in the start of the prompt:
  - `fast`: search, find, read, list, summarize, rename, format, boilerplate, explore.
  - `standard`: implement, fix, debug, refactor, review, migrate, investigate.
  - `frontier`: design, architecture, root cause, race, deadlock, security, subtle.
  - When words of several tiers appear, the larger wins. With no signal, it picks `standard`. Below the first level of subagents, a guess never picks `frontier`.
- **Resumed subagents** keep the model they started on. Their history (thinking, cache) belongs to it.
- **Fallback.** When the wanted tier lists no model, the next tier up is tried, as long as it is still below the ceiling (or, with a profile, at it). Otherwise the parent's model is used.
- **Internal work:** thread titles and context compaction summaries (for models without server-side compaction) use the fast tier. A project context agent builds on the standard tier and updates from recent changes on the fast tier, both capped by the project's model. Context change detection makes no model call.

The parent's prompt asks it to set `tier`: `fast` for mechanical work, `frontier` only for the genuinely hard parts. The guidance lives in the `task` tool's description, so it is there only when the setting is on.

## Model profiles: mixing providers

A model profile says which model serves each tier, and it may span providers: Claude Opus and Sonnet for hard and everyday work, Gemini Flash-Lite for quick work. The router still decides the tier; the profile only decides which model serves it. The user picks one with `agent.modelProfile` (under the Smart toggle in the model picker, or Settings → Agents + Models). The default, `thread` ("Follow the thread's provider"), is the behaviour above, unchanged.

```json
{
  "id": "claude-gemini-lite",
  "title": "Claude, Gemini for quick work",
  "tiers": {
    "frontier": "anthropic:claude-opus-*",
    "standard": "anthropic:claude-sonnet-*",
    "fast": ["gemini:gemini-*-flash-lite*", "anthropic:claude-haiku-*"]
  }
}
```

- **Entries are globs**, `<providerId>:<model id glob>`, resolved like a provider's `tiers`: the newest model the provider lists that matches. A new release in a family (`claude-sonnet-6`) is picked up with no update. A tier takes one entry or a list, best first; the first entry whose provider has a key and lists a match serves the tier.
- **Fallback.** When no entry of the tier qualifies (no key, no match, or out of bounds), the thread's own provider serves the tier as without a profile. A subagent never fails because of its profile. A tier the profile leaves out is served the same way. A profile id that no longer exists (its extension turned off) means `thread`.
- **Bounds hold across providers.**
  - The profile picks for every tier up to and including the parent's: the parent's tier is its model's tier, and a parent whose model has no tier isn't routed. So a thread on Gemini Neon (standard) under a profile whose `standard` is Sonnet sends everyday work to Sonnet, and quick work to the profile's `fast`. Its hard work stays on Neon, since frontier is above its tier.
  - Never above the parent's tier: a profile's model must sit at or below the parent's tier, by its own provider's `tiers` when it has one, else by the slot the profile puts it in.
  - The profile's `frontier` serves hard work only when the parent is itself on a frontier model (a thread on Carbon under the Claude profile sends frontier work to Opus, which costs the same). For threads, it is the model to choose in the model picker.
  - When no entry of the parent's own tier qualifies, that work stays on the parent's model, as without a profile; the provider's other models of that tier are never swapped in.
  - Price: listed prices (input plus output per token) are compared across providers, and a model costing more than the parent's is skipped. When either price is unknown, the model is treated as above the ceiling, unless it comes from the parent's own provider (whose tiers already order it, as before) or the profile names it exactly, with no glob characters (`ollama:qwen3-coder:30b`). Bedrock lists no prices, so the bundled Claude profile's Bedrock entries serve threads on Bedrock, not threads on other providers.
  - Effort rules are unchanged: fast work runs at low effort.
- **Who follows the profile:** subagents, scouts (offered only to agents above the fast tier) and the project context agent, which all start with a fresh history. Threads and forks stay on the user's model; resumed subagents keep the model they started on. Internal side calls stay on the thread's provider: titles and auto-grouping use the thread provider's fast model, and compaction summaries read the agent's own history (thinking blocks signed by its provider), so they don't cross providers.
- **Where profiles come from.** Extensions contribute them (`contributes.modelProfiles`, docs/extensions-design.md §6). The bundled `muon.providers` ships four: Claude (Opus / Sonnet / Haiku, from Anthropic or else Bedrock), Gemini (Carbon / Neon / Flash-Lite or Hydrogen), OpenAI (Astra / Sol / Luna or Terra), and "Claude, Gemini for quick work" (Opus / Sonnet / Flash-Lite). Users add their own in `settings.json` as `agent.modelProfiles` (the same shape; chosen as `user/<id>`).
- **The builder** writes `agent.modelProfiles` for the user. It opens from "New profile…" in the profile menu and from Settings. For each tier it offers the model families of every provider with a key, as `provider:glob` entries, so a saved profile follows new releases. Each `ProviderSummary` carries these families in `tiers` (`Entry::tier_models` in `provider/registry.rs`). The logic is in `src/features/providers/profile-builder.ts`.
- **The picker** lists each profile with what its tiers resolve to now ("Hard work: Claude Opus 5.5 · Everyday: Claude Sonnet 5.5 · Quick: Gemini 3.5 Flash-Lite"). A profile with a tier that only a provider without a key could serve says so ("Needs a Gemini key") and can't be chosen; picking it opens Settings → Providers. The summaries come from `Engine::model_profiles` (`engine/model_profiles.rs`).
- **The sidebar and the routed-model label** name the provider when a subagent's model comes from another provider than its thread's ("Claude Sonnet 5.5 · Anthropic").

### Keeping profiles current

Models change often. Three things keep profiles current, cheapest first:

1. **Globs** follow new versions within a family with no update at all.
2. **App releases.** Bundled extensions ship as app resources and update with the app, which updates itself from GitHub releases (docs/releasing.md). A new family (a renamed tier, a new provider) goes out this way.
3. **Marketplace extensions.** Any installed extension can contribute profiles, and installed extensions get the marketplace's daily update checks (`extensions.checkForUpdates`, auto-install with `extensions.autoUpdate`). A profile pack published to the marketplace under a non-`muon` publisher updates between app releases with no new code.

The marketplace can't update the bundled `muon.providers` itself between releases: installs are validated as non-bundled (`install.rs` calls `validate::load(root, false)`), and `validate.rs` reserves the `muon.` publisher for bundled extensions, so a marketplace copy of a `muon.*` id is rejected; update checks (`Engine::extension_check_updates`) only look at `state.installed` entries from a marketplace source, which bundled extensions never are. Letting it would take: accepting a `muon.*` id from a first-party source only (with that source's identity pinned in the app), recording it in `state.installed`, and loading the newer of bundled and installed (`registry::without_shadowed` already ranks installed above bundled). That's a trust decision for the marketplace, not something profiles need, so it isn't built: globs plus app releases cover the bundled profiles.

### Why there's no automatic "strengths" picking

Routing doesn't pick a provider by what a model is said to be good at. Such claims go stale with every release, can't be checked without a model call, and would move work, and the user's code, to a provider the user didn't choose. A profile is an explicit, visible choice; the router only decides how big a job is.

## Scouts: skim with a cheap model, read with a smart one

With efficient reads (`agent.efficientReads`) and smart models both on, agents also get a `scout` tool, when their provider has a `fast` model under their own. An agent asks a question ("where is tab pinning saved, and what reads it?"); a subagent on the fast tier, titled "Scout: <topic>", searches with read-only tools (grep, glob, outlines, ranged reads) and reports a 1–3 sentence answer plus ranked ranges (`path:start-end — why it matters`). The asking agent then reads only those ranges on its own model. Scouts can't delegate, ask the user or keep a task list; their brief is `SCOUT_GUIDANCE` in `prompt.rs`, and the tool lives in [`engine/scout.rs`](../crates/muon-core/src/engine/scout.rs).

Without a fast tier, or with either setting off, there's no `scout`, and the reading guidance tells agents to grep for names and read outlines themselves.

Efficient reads themselves (`tools/focused.rs`, `tools/outline/`, `tools/reads.rs`): files over 400 lines open as their outline plus the first 80 lines; `read_file` takes `symbol`, `mode: "outline"`, `full` and `force`; a range the model already has from an unchanged file comes back as "unchanged" (reset by compaction); and `edit_file` takes several `edits` at once and, when `old_string` matches more than once, uses the one match inside lines the agent has read.

The model a subagent runs on is its `AgentInfo.options.model`, announced in `Spawned`. The UI shows it on subagent cards and rows when it differs from the thread's model, and prices the subagent's usage with it.

## Not in v1

- **Switching models mid-thread** (for example, using fast after a run of reads and greps, then returning to the user's model). Every switch misses the prompt cache twice, on the way down and on the way back up, and drops the thinking blocks the other model can't read. That loses preserved thinking on the thread that is doing the orchestrating. Subagents get most of the savings with none of this, since each one starts with a fresh history.
- **A per-thread cost budget** that shifts toward cheaper tiers as it is used up. The ceiling rule plus `auto` cover the common case. A budget needs a cost UI first.
- **Tool mix as a signal.** `task` subagents have the same tools as their parent, so it says nothing yet. Scouts are the one read-only kind, and they always run on the fast tier.

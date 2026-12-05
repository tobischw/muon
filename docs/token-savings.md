# Token savings from smart models, efficient reads and compaction

An estimate of how much the recent cost work saves, measured against real usage. The history used is local (`~/.muon/threads`, 13 hours, Dec 4–5 2026). Everything below is aggregates only.

**Summary.** On this history, the changes would have cut spend by about **16–21%** ($9.3–12.5 of $59.5). Nearly all of that comes from routing subagents to smaller models. The rest of the levers are small here, because the threads, which stay on the user's model, are 58% of the spend.

## Method and assumptions

- **Data:** 36 threads, 1 fork, 23 subagents and 8 context agents, making 1,452 model calls. Per-call tokens come from `usage` events, which are running totals per agent that reset when the app restarts, so each call is the difference from the previous total. Models come from `spawned` and `configured` events. Tool output comes from the stored model histories, which exist for 55 of the 68 agents. Subagents from before histories were saved are missing there, so the tool-output figures are slightly low.
- **Prices** ($/M tokens: input, output, cache read, cache write) are from `muon.providers`, checked against current Anthropic prices:
  - Opus 5.5: 4, 20, 0.20, 5
  - Sonnet 5.5: 2, 10, 0.10, 2.5
  - Haiku 5.5: 0.10, 0.50, 0.01, 0.125, and 0.50 and 2.50 above a 100K-token prompt, applied per call
  - Gemini 4 Neon: 3, 15, 0.15

  Cache writes use the 5-minute TTL (1.25×), which is the default. The provider file has no cache prices for Haiku 5.5; the usual 0.1× read and 1.25× write are assumed.
- **Smart models counterfactual:** the main assumption is that **a smaller model uses the same tokens**. Each subagent's recorded tokens are repriced at the model routing would give it.
  - The tier is decided by the shipped `auto_tier` in `engine/routing/heuristics.rs`. The source is compiled unchanged into a scratch harness and run on each subagent's description and prompt at its real depth.
  - Then the ceiling rule from `routing::routed_options` applies: nothing above the parent's model, and no tier that costs more.
  - Two variants: **auto** uses the heuristic for every task; **asked** keeps the tier the parent actually set (7 tasks did) and uses the heuristic for the rest.
  - The sensitivity cases add 20% or 40% tokens on the fast tier. A pessimistic case also adds 20% on standard and redoes a quarter of the fast tasks on standard.
- **Baseline ("before"):** every agent on its thread's model, so the 4 subagents that already ran on Sonnet are repriced at Opus. That is $59.51, against $57.67 actually spent.
- **Tokens from text:** tool output is counted at 3.5 characters per token, which is an estimate.

## 1. Baseline

| | Calls | Input | Cache read | Cache write | Output | Cost |
|---|---:|---:|---:|---:|---:|---:|
| Threads (incl. 1 fork) | 928 | 0.80M | 51.4M | 2.14M | 0.59M | $33.34 |
| Subagents | 467 | 0.00M | 32.7M | 2.06M | 0.39M | $22.86 |
| Context agents | 43 | 0.00M | 0.67M | 0.18M | 0.02M | $1.45 |
| Title calls | 14 | 0.003M | 0 | 0 | 0.0002M | $0.02 |
| **Total** | **1,452** | **0.80M** | **84.8M** | **4.37M** | **1.00M** | **$57.67** |

- **Cache hit rate:** 94.2% of prompt tokens were cache reads.
- **Where the money goes:** cache writes $21.05 (36%), output (including thinking) $18.63 (32%), cache reads $15.58 (27%), uncached input $2.41 (4%). Cache writes cost more than all the cache reads, because each new agent and each tool result is written once at 1.25×.
- **By model:** Opus 5.5 $48.16, Gemini 4 Neon $7.67, Sonnet 5.5 $1.84.

## 2. Smart models

**Subagents.** Their spend before smart models was $24.70.

| Variant | Fast | Standard | Frontier (stays on Opus) | Cost after | Saved |
|---|---:|---:|---:|---:|---:|
| asked, same tokens | 2 | 17 | 4 | $15.55 | **$9.15 (37%)** |
| auto, same tokens | 4 | 13 | 6 | $15.95 | $8.76 (35%) |
| auto, +20% tokens on fast | | | | $16.02 | $8.68 |
| auto, +40% tokens on fast | | | | $16.10 | $8.60 |
| pessimistic: +20% standard, +40% fast, ¼ of fast redone on standard | | | | $17.35 | $7.35 (30%) |

- **Most of the saving is Sonnet.** With no signal, the heuristic picks `standard`, and Sonnet 5.5 costs exactly half of Opus 5.5 on every token type.
- **Haiku is so cheap that extra tokens there barely matter.** +40% on the fast tier costs about $0.15. The real risk on that tier is quality, not price.
- **The heuristic and the parent disagreed on 4 of the 7 tasks** where the parent set a tier itself. Twice the heuristic picked frontier where the parent asked for standard (more expensive), and twice it picked fast. In 4 subagents only the description was stored, so the heuristic saw no prompt.

**Context agents.** There were 7 builds, moved to Sonnet, and 1 update, moved to Haiku. Cost goes from $1.45 to $0.65, saving **$0.80**.

**Titles.** 14 calls of about 200 tokens each. On Opus they cost $0.015; on Haiku, $0.0004. Titles already used a cheap `titleModel` before tiers existed, so the real saving is about $0.

## 3. Efficient reads and compaction

**Status in the tree:**
- Client-side compaction has landed (`engine/compaction`, called from `runner.rs`). It uses the fast tier as the summarizer and is for models without server-side compaction.
- Efficient reads (`agent.efficientReads`) are being wired in. `tools/reads.rs` has the read ledger, `tools/outline` has the outlines, and `read_file` is not switched over yet.
- No benchmark or measured numbers were found for either. The figures below are estimates from this history.

**Tool output in context:**
- Tool results put about 1.41M tokens into context. Later requests read them again from cache about **32.1M times** (token-requests), which is 38% of all cache reads.
- Keeping tool output in context cost about **$11.78**, 20% of spend: $6.05 to write it to the cache, then $5.73 to read it.
- `read_file` is about half of that: 715K tokens, read 17.8M times. Next are `bash` at 501K and `grep` at 95K.

| `read_file` result size | Reads | Tokens | Cost in context |
|---|---:|---:|---:|
| under 2K tokens | 350 | 252K | $2.08 |
| 2–5K | 81 | 247K | $1.88 |
| 5–10K | 24 | 156K | $1.35 |
| over 10K | 4 | 60K | $0.77 |

| Lever | Estimate | Method |
|---|---:|---|
| **Outlines instead of large whole-file reads** | **$0.81–1.67** | 71 whole-file reads (no offset or limit) were over 2K tokens: 305K tokens, $2.79 in context. All were in languages the outline scanner supports (`.rs` 34, `.tsx` 14, `.ts` 11, `.md` 7, `.py` 5). Assumes 30–60% of those tokens are avoided by reading the outline and then only the needed ranges. |
| **Skipping unchanged re-reads** | **$0.01–0.05** | 58 of 454 reads (13%) were of a file the same agent had already read. Only 4 repeated lines it already had, with the same line numbers and text (1.3K tokens), which is what the ledger skips. Counting any repeated line text in the same file gives at most 7.6K tokens. Agents here mostly re-read after edits or read new ranges. |
| **Client compaction for Gemini (150K, fast summarizer)** | **$0.38–0.84** | Each agent's real prompt sizes are replayed. At a crossing, everything but a 4K summary and the recent turns is dropped. Later calls are cheaper by the dropped tokens at their own input rate, minus the summary call and the new prefix's cache write. Gemini threads reached 246K tokens (41 calls above 150K); this gives 1 compaction, saving $1.00 for $0.16. The low end has the thread's own model write the summary ($0.62). Claude threads stayed under 150K, where server-side compaction already applies. |
| *Not shipped: compacting every agent at 100K* | *−$1.22 to +$4.44* | Same replay: 16 compactions and $7.57 less input. It pays off only if the transcript comes from cache, as with server-side compaction. With an uncached own-model summary it loses money, and it would cost detail that agents then re-read. Shown only as an option for `context.compactAtTokens`. |

## 4. Combined

Savings are measured against the $59.51 baseline. The read levers are priced at the models routing picks, so they don't double count.

| Rank | Lever | Saved | Share |
|---:|---|---:|---:|
| 1 | Smart models: subagents | $7.35–9.15 | 12.4–15.4% |
| 2 | Efficient reads: outlines (estimate) | $0.81–1.67 | 1.4–2.8% |
| 3 | Smart models: context agents | $0.80 | 1.3% |
| 4 | Compaction: Gemini at 150K (estimate) | $0.38–0.84 | 0.6–1.4% |
| 5 | Efficient reads: unchanged re-reads | $0.01–0.05 | <0.1% |
| 6 | Smart models: titles | ~$0 | — |
| | **Total** | **$9.35–12.53** | **15.7–21.0%** |

**Not counted:**
- **Quality.** A smaller model can miss things, and outlines or compaction can lead to extra reads. The pessimistic subagent case covers retries only roughly.
- **Latency.** Sonnet and Haiku are faster, which is a gain this doesn't measure.
- **Low effort on the fast tier.** It should cut output and thinking tokens, which would add savings.
- **Sample size.** One user over 13 hours is small, and the largest subagent alone is a fifth of the subagent spend.

**What's left is mostly threads.** They are 58% of spend and stay on the user's model by design. Within them, the largest costs are output and thinking ($10.91) and cache writes ($10.69). Lower effort on routine turns, or fewer large tool outputs per turn, would do more there than any lever above.

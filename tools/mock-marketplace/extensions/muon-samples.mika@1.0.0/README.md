# Mika

Adds Mika, a demo external agent, to your threads. Mika is a colleague at Muon, a fictional company that sells usage-based billing. It knows the company's people, teams, current projects and a few internal docs, and answers through Claude with your own Anthropic key.

Mika runs as a small local server that speaks the [A2A protocol](https://a2a-protocol.org/latest/specification/), the same way a company agent would. This extension only tells Muon where it is.

## Try it (30 seconds)

1. In a terminal at the Muon repo, run `pnpm mika`. It prints `Mika is listening on http://localhost:4747/a2a`.
2. Install **Mika** from the Extensions tab.
3. In any thread, write `@Mika who owns the rating engine, and is she around right now?`
4. Muon asks once before sharing the thread with Mika. Choose **Share and send**. Mika's reply appears in the thread under its own name.

Mention `@Mika` again to follow up. Mika sees the thread as you saw it: your messages, the agent's replies and one line per tool call. It never sees file contents or tool output.

## What Mika knows

Everything Mika knows is in `tools/mika/org/` in the Muon repo: 15 people in four teams, five projects with dates and open questions, the on-call and release process, a decision record and the team rituals. Ask it things like:

- "Can multi-currency still ship before the freeze?"
- "Who should review a change to the Kafka partitioning?"
- "Why did we pick ClickHouse over Druid?"

When something isn't in those files, Mika says it doesn't know.

## Setup

- **Key:** Mika uses `ANTHROPIC_API_KEY`, or the Anthropic key you saved in Muon's settings (`apiKeys.anthropic` in `~/.muon/config.json`). Without one it still starts, and replies explain how to add one.
- **Port:** set `MIKA_PORT` to run it elsewhere, then change the URLs here to match (or put the agent in `~/.muon/agents/mika.json` instead).

See `tools/mika/README.md` for the server's details.

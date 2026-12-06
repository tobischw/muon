# Smart models and profiles

Not every part of a task needs the biggest model. With smart models on, subagents doing simple work, like searching and reading, get a smaller and cheaper model, while the hard parts stay on the one you chose.

## How it works

Providers sort their models into three tiers:

| Tier | For | Anthropic's, for example |
|---|---|---|
| Hard work | Planning, design, subtle bugs | Opus |
| Everyday | Implementing, fixing, reviewing | Sonnet |
| Quick | Searching, reading, renaming, formatting | Haiku |

Each subagent gets a tier, from what its parent asks for or from the words in its task. Then Muon picks that tier's model.

Your choice is always the ceiling: a subagent never gets a bigger tier, or a more expensive model, than its thread. Threads themselves always stay on the model you picked, and so do forks.

Smart models are on by default. Turn them off with the **Smart models** switch at the foot of the model picker, or in **Settings → Agents + Models**. Off, every agent runs on its thread's model.

## Model profiles

Without a profile, the tiers come from the thread's own provider, so no other key is needed. A **model profile** names the model for each tier, and can mix providers: Claude for hard and everyday work, and something faster for quick work.

Choose one under the Smart models switch in the model picker, or in **Settings → Agents + Models → Model profile**. The picker shows what each tier resolves to now, and says so when a profile needs a key you haven't added ("Needs a Gemini key").

The built-in profiles:

| Profile | Hard work | Everyday | Quick |
|---|---|---|---|
| Follow the thread's provider (default) | The thread's provider's own tiers | | |
| Claude | Opus | Sonnet | Haiku |
| Gemini | Carbon | Neon | Flash-Lite or Hydrogen |
| OpenAI | Astra | Sol | Luna or Terra |
| Mercury | Mercury 3 | Mercury 3 | Mercury 3 |
| Claude, Mercury for quick work | Opus | Sonnet | Mercury 3, else 2.5 |
| Claude, Gemini for quick work | Opus | Sonnet | Gemini Flash-Lite |

The Claude profile uses Anthropic, or Bedrock when that's where your Claude key is. Profiles follow new versions in a model family on their own, so a new Sonnet is picked up with no update.

**Claude, Mercury for quick work** suits long sessions with many small subagents: Mercury is a diffusion model that writes a whole block at once, so it's fast and cheap for mechanical work. It needs an Inception key besides Anthropic's.

The ceiling still holds across providers: a profile's model is skipped when it costs more per token than the thread's, and that work stays on the thread's provider.

## Your own profiles

Add profiles to `~/.muon/settings.json` under `agent.modelProfiles`. Each tier names models as `provider:glob`, best first:

```json
{
  "agent.modelProfiles": [
    {
      "id": "claude-local",
      "title": "Claude, local model for quick work",
      "tiers": {
        "frontier": "anthropic:claude-opus-*",
        "standard": "anthropic:claude-sonnet-*",
        "fast": ["ollama:qwen3-coder:30b", "anthropic:claude-haiku-*"]
      }
    }
  ]
}
```

Then pick it as the model profile. Extensions can contribute profiles too.

## Scouts

With smart models and **Efficient reads** both on, agents can send a **scout**: a quick subagent on the fast tier that searches the code read-only and answers with the few line ranges worth reading. The asking agent then reads only those, on its own model. Scouts show in the sidebar as "Scout: …".

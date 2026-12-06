# Model providers

Adds the built-in model providers. Each provider is one JSON file in `providers/`, in the same format that you use for your own providers.

| Provider | Id | API | Key from the environment |
|---|---|---|---|
| Anthropic | `anthropic` | Messages | `ANTHROPIC_API_KEY` |
| OpenAI | `openai` | Responses | `OPENAI_API_KEY` |
| Google Gemini | `gemini` | `streamGenerateContent` | `GEMINI_API_KEY` |
| Inception | `inception` | Chat Completions | `INCEPTION_API_KEY` |
| OpenRouter | `openrouter` | Chat Completions | `OPENROUTER_API_KEY` |
| Amazon Bedrock | `bedrock` | Bedrock runtime | `AWS_BEARER_TOKEN_BEDROCK`, or your AWS credentials |

## Add a key

1. Open Settings → Providers.
2. Select the provider.
3. Paste the key.

Muon keeps keys in `~/.muon/config.json`, which only you can read. If no key is saved, Muon reads the variable in the table. Apps that you open from the Dock or Finder do not see variables that your shell sets.

Bedrock can also sign requests with the AWS credentials that the AWS CLI uses. The region comes from `AWS_REGION`, then from your AWS profile.

Inception serves the Mercury diffusion models. Mercury writes a whole block of text at a time, so a reply streams in large pieces. Inception stops its API after 28 December 2026.

## Choose a model

Model ids have the form `<providerId>:<model>`, for example `openai:gpt-6.2-sol` or `bedrock:us.anthropic.claude-opus-5-5`. An id without a provider goes to Anthropic.

## Model profiles

With smart models on, subagents doing everyday or quick work run on a smaller model. A model profile says which model that is for each tier, and it can mix providers. This extension adds six:

| Profile | Hard work | Everyday | Quick |
|---|---|---|---|
| Claude | Claude Opus | Claude Sonnet | Claude Haiku |
| Gemini | Gemini Carbon | Gemini Neon | Gemini Flash-Lite, else Hydrogen |
| OpenAI | GPT Astra | GPT Sol | GPT Luna, else Terra |
| Mercury | Mercury 3, else 2.5 | Mercury 3, else 2.5 | Mercury 3, else 2.5 |
| Claude, Gemini for quick work | Claude Opus | Claude Sonnet | Gemini Flash-Lite |
| Claude, Mercury for quick work | Claude Opus | Claude Sonnet | Mercury 3, else 2.5 |

The Claude profile uses Bedrock when Anthropic has no key. Each entry is a glob such as `anthropic:claude-sonnet-*`, and the newest listed match is used, so new versions are picked up without an update.

Choose a profile in the model picker, under Smart, or in Settings → Agents + Models. The default, Follow the thread's provider, uses the thread's own provider. To add your own, edit `agent.modelProfiles` in `settings.json`.

## Change a built-in provider

To change a built-in provider, put a file with the same `id` in `~/.muon/providers/<id>.json`. For example, use this to send Anthropic requests through a proxy. Your file replaces the built-in file completely. If you delete your file, the built-in provider comes back.

If you turn off this extension, Muon keeps only the providers from your own files and from other extensions.

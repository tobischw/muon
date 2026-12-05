# Model providers

Adds the built-in model providers. Each provider is one JSON file in `providers/`, in the same format that you use for your own providers.

| Provider | Id | API | Key from the environment |
|---|---|---|---|
| Anthropic | `anthropic` | Messages | `ANTHROPIC_API_KEY` |
| OpenAI | `openai` | Responses | `OPENAI_API_KEY` |
| Google Gemini | `gemini` | `streamGenerateContent` | `GEMINI_API_KEY` |
| OpenRouter | `openrouter` | Chat Completions | `OPENROUTER_API_KEY` |
| Amazon Bedrock | `bedrock` | Bedrock runtime | `AWS_BEARER_TOKEN_BEDROCK`, or your AWS credentials |

## Add a key

1. Open Settings → Providers.
2. Select the provider.
3. Paste the key.

Muon keeps keys in `~/.muon/config.json`, which only you can read. If no key is saved, Muon reads the variable in the table. Apps that you open from the Dock or Finder do not see variables that your shell sets.

Bedrock can also sign requests with the AWS credentials that the AWS CLI uses. The region comes from `AWS_REGION`, then from your AWS profile.

## Choose a model

Model ids have the form `<providerId>:<model>`, for example `openai:gpt-6.2-sol` or `bedrock:us.anthropic.claude-opus-5-5`. An id without a provider goes to Anthropic.

## Change a built-in provider

To change a built-in provider, put a file with the same `id` in `~/.muon/providers/<id>.json`. For example, use this to send Anthropic requests through a proxy. Your file replaces the built-in file completely. If you delete your file, the built-in provider comes back.

If you turn off this extension, Muon keeps only the providers from your own files and from other extensions.

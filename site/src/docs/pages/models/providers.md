# Providers

A provider is where models come from. Six are built in, and you can add any service that speaks one of their APIs, including models running on your own Mac.

![Settings → Providers with the built-in providers and a local Ollama](shot:providers "Settings → Providers: keys, models, and what each provider says about your remaining limits.")

## Built in

| Provider | Models | Key |
|---|---|---|
| Anthropic | Claude | `ANTHROPIC_API_KEY` |
| OpenAI | GPT | `OPENAI_API_KEY` |
| Google Gemini | Gemini | `GEMINI_API_KEY` |
| OpenRouter | Models from many vendors | `OPENROUTER_API_KEY` |
| Inception | Mercury | `INCEPTION_API_KEY` |
| Amazon Bedrock | Claude and other models on AWS | AWS credentials, or a Bedrock API key |

Add keys in **Settings → Providers**. They're saved in `~/.muon/config.json`, readable only by you, and used only to call that provider. A saved key is used before the environment variable. A key can also come from a command, such as a password manager: see [Keys from a command](/docs/models/key-commands).

Each provider's models come from its own API, fetched at startup, when you save a key and when you click **Reload**. Settings also shows what the provider reports about your rate limits or remaining credit, without spending tokens to find out.

> Inception is shutting its API down after 28 December 2026.

## Amazon Bedrock

Bedrock uses your AWS credentials the way the AWS CLI finds them: environment variables, then the `default` profile in `~/.aws`, including SSO (run `aws sso login` first). Or paste a Bedrock API key. Settings shows where the credentials came from.

To use another profile or region, override the built-in provider with `~/.muon/providers/bedrock.json`, since apps opened from the Dock don't see your shell's variables. The full file and the IAM permissions it needs are in [providers.md](https://github.com/tobischw/muon/blob/main/docs/providers.md#amazon-bedrock).

## Adding a provider

Providers are small JSON files. To add one, click **Add provider…** in Settings → Providers and paste it, or save it as `~/.muon/providers/<id>.json`. This one adds Ollama, running locally:

```json
{
  "id": "ollama",
  "name": "Ollama",
  "api": "openai-chat",
  "baseUrl": "http://localhost:11434/v1",
  "auth": null,
  "preferred": ["qwen3-coder*"],
  "modelHints": [{ "match": "qwen3-coder*", "contextWindow": 262144 }]
}
```

Its models then appear in the model picker, as `ollama:qwen3-coder:30b` and so on. LM Studio, vLLM, Groq, Together and most proxies work the same way with `openai-chat`.

- A file with the same `id` as a built-in provider replaces it, for example to send Anthropic requests through a company proxy. Delete the file to get the built-in back.
- A file with a mistake never breaks anything: Settings names the field that's wrong, and the provider is skipped.

Every field is described in [providers.md](https://github.com/tobischw/muon/blob/main/docs/providers.md).

## Switching models mid-thread

You can change a thread's model at any point, even to another provider. Muon keeps the conversation in one format and translates it for each API. Long threads are summarized when they near the model's context window; see [Spending fewer tokens](/docs/models/token-savings).

# Model providers

Muon talks to model providers through small JSON files. Anthropic, OpenAI, Google Gemini, Inception, OpenRouter and Amazon Bedrock come built in, as files in exactly this format, contributed by the bundled `muon.providers` extension (`src-tauri/resources/extensions/muon.providers/providers/`). Any extension can contribute providers the same way. To add a provider, drop `<id>.json` into `~/.muon/providers/` or paste it into Settings → Providers → Add provider. A file with the same `id` as a built-in provider replaces it, for example to point Anthropic at a proxy. Deleting the file brings the built-in back.

A file that doesn't parse never breaks anything: Settings shows the error, naming the field, and the provider is skipped. A broken override leaves the built-in provider in use.

## The format

```json
{
  "id": "openai",
  "name": "OpenAI",
  "api": "openai-responses",
  "baseUrl": "https://api.openai.com/v1",
  "auth": { "env": "OPENAI_API_KEY", "header": "Authorization", "prefix": "Bearer " },
  "headers": {},
  "modelList": "openai",
  "preferred": ["gpt-*-astra", "gpt-*-sol"],
  "tiers": { "frontier": ["gpt-*-astra"], "standard": ["gpt-*-sol"], "fast": ["gpt-*-luna"] },
  "modelHints": [
    { "match": "gpt-6*", "reasoning": true, "contextWindow": 1050000 },
    { "match": "gpt-*-astra", "note": "Best" },
    { "match": "gpt-6.2-astra", "pricing": { "input": 8, "output": 40, "cacheRead": 0.4, "cacheWrite": 10 } }
  ],
  "models": []
}
```

| Field | |
|---|---|
| `id` | Lowercase letters, digits, `-`, `_`, `.`. Models are addressed as `<id>:<model>`. |
| `name` | Shown in the model picker. |
| `api` | The wire protocol: `anthropic-messages`, `openai-responses` (OpenAI's Responses API), `openai-chat` (Chat Completions, which OpenRouter, Ollama, LM Studio, vLLM, Groq and Together speak), `gemini` (`streamGenerateContent`) or `bedrock` (Amazon Bedrock's runtime API, see [Amazon Bedrock](#amazon-bedrock)). |
| `baseUrl` | Requests go to `baseUrl` + `/messages`, `/responses`, `/chat/completions`, `/models/<id>:streamGenerateContent` or `/model/<id>/…`. `{region}` in it is replaced by the region. |
| `region` | AWS providers: the region requests go to. Defaults to `AWS_REGION`, then the AWS profile's region. |
| `auth` | Where the key goes: `header`, an optional `prefix`, and an optional `env` variable to read it from when none is saved in Settings. With `aws` (`{"service": "bedrock", "profile": "work"}`), requests without a key are signed with AWS Signature V4 using the standard AWS credentials instead; `profile` is optional. `null` for servers that need no key. |
| `headers` | Extra headers sent with every request. |
| `modelList` | How to ask which models exist: `openai` (`GET /models`, the de facto standard that OpenAI-compatible servers share), `anthropic`, `gemini`, `bedrock`, or `none`. Defaults to the one that goes with `api`. |
| `preferred` | Model id globs, best first. Models are listed in this order, and the provider's default model is the newest match of the first glob that matches. |
| `modelHints` | Facts the model list doesn't give, for models whose id matches the `match` glob. Later hints override earlier ones. |
| `tiers` | Model id globs for the provider's `frontier`, `standard` and `fast` models, best first within each, e.g. `{"fast": ["claude-haiku-*"]}`. Smart models run simpler subagent work on a smaller tier, never above the model the user chose; see [Model routing](model-routing.md). The `fast` tier also names threads: the newest listed match of its first glob that matches is used, else a model whose hint `note` is "Cheapest", then "Fast", else the thread's own model. `titleModel` is the older name for `tiers.fast` and still works. |
| `models` | Model ids to offer when there's no model list (`"modelList": "none"`). |
| `rateLimits` | Rate limits the API reports in the headers of each response. See [Limits and credit](#limits-and-credit). |
| `balance` | Where to ask how much credit the key has left. See [Limits and credit](#limits-and-credit). |
| `serverTools` | The provider's own tools (web search, page reading) behind Muon's generic names, for extensions that turn them on. See [Provider tools](#provider-tools). |

Every field of a hint is optional:

| Hint field | |
|---|---|
| `label`, `note` | Display name, and a word for the picker such as "Best" or "Fast". |
| `contextWindow`, `maxOutputTokens` | In tokens. |
| `reasoning` | The model takes a reasoning effort, and its reasoning summaries are shown. |
| `efforts` | The efforts it accepts (`low`, `medium`, `high`, `xhigh`, `max`). Other efforts are clamped to the nearest one. |
| `defaultEffort` | The effort the model is tuned for. New threads use it unless the user chose a default effort; without it they use `high`. |
| `images`, `pdfs` | It reads images and PDFs. Otherwise they're replaced by a short note. |
| `fallbacks`, `compaction` | Claude only: server-side refusal fallbacks (not on Bedrock) and context compaction. |
| `progressUpdates` | Claude only: the model writes short progress updates between tool calls. Threads show those instead of reasoning summaries (`display: "updates"`) unless "Show the agent's reasoning" is on. |
| `pricing` | USD per million tokens: `input`, `output`, `cacheRead`, `cacheWrite`. Each is optional. |
| `serverTools` | Changes to the provider's `serverTools` for these models: fields set here replace the provider's, and `null` removes a tool the models don't offer. |

## Where models come from

The provider's API is the only source of the model list. Muon fetches it at startup, when a key is saved and on Reload, and keeps the last list in `~/.muon/models/<id>.json` for when the provider can't be reached. With no list and nothing cached, the provider shows no models, which is also the case without a key, since it couldn't be used anyway.

What the list reports is used first, then the hints:

- **Anthropic** reports display names, context and output limits, and capabilities (images, PDFs, adaptive thinking, effort levels, compaction). Thinking and effort are sent only to models that report them, so older models keep working.
- **Gemini** reports display names and token limits. Which thinking settings a model takes isn't reported, so the built-in file hints `reasoning` for Gemini 3 and 4.
- **OpenAI** reports only ids, so reasoning, context windows and prices come from hints.
- **OpenRouter** reports names, context lengths, prices, reasoning, input types and tool support. Models without tool support are hidden, because Muon's agents need tools.
- **Inception** reports names, context and output limits, prices, input types, tool support and the endpoints of each model. Models without the `chat.completions` endpoint are hidden. Reasoning comes from the built-in file's hints.
- **Bedrock** reports names, image input, and how each model can be called. Context windows, thinking and PDF support come from the built-in file's hints.
- Every list is filtered of models that aren't for chat (embeddings, speech, images, moderation) and of dated snapshots.

A model nothing is known about gets conservative settings: no reasoning effort, and for `openai-chat` no images or PDFs.

## Limits and credit

Settings → Providers shows what a provider says about the room that is left. Muon spends nothing to find out: it reads headers of the replies that agents get anyway, and it asks the `balance` endpoint, which costs no tokens.

`rateLimits` lists the rate limits to read from response headers. `headers` names the three headers of one limit, with `{field}` replaced by `limit`, `remaining` and `reset`:

```json
"rateLimits": [
  { "name": "Requests", "headers": "x-ratelimit-{field}-requests" },
  { "name": "Tokens", "headers": "x-ratelimit-{field}-tokens" }
]
```

The reset header may hold a time (`2026-01-31T12:00:00Z`), a duration (`6m0s`, `20ms`) or a number of seconds. A missing header leaves that value unknown. The values describe the moment of the last reply, so they show with their age.

`balance` names a JSON document that reports the key's credit in USD. `path` is fetched with GET, relative to `baseUrl`, with the provider's key. `remaining`, `limit` and `used` are JSON pointers into the reply, and each is optional:

```json
"balance": { "path": "key", "remaining": "/data/limit_remaining", "limit": "/data/limit", "used": "/data/usage" }
```

Muon asks when Settings → Providers opens and after each reply from the provider, at most every 30 seconds.

The built-in files read the rate limits of Anthropic and OpenAI, and OpenRouter's credit. Gemini and Bedrock report neither; their quotas are in the Google Cloud and AWS consoles.

## Provider tools

Some providers run tools themselves: web search, and reading a page. An extension turns them on by a generic name (`"providerTools": ["webSearch", "webFetch"]`, see `extensions-design.md` §6), and `serverTools` says what each name is for this provider. A provider without an entry simply doesn't get the tool, and the thread says so.

```json
"serverTools": {
  "webSearch": {
    "tool": { "type": "web_search_20250305", "name": "web_search" },
    "maxUses": "/max_uses",
    "allowedDomains": "/allowed_domains",
    "blockedDomains": "/blocked_domains"
  }
},
"modelHints": [
  { "match": "claude-opus-5*", "serverTools": { "webSearch": { "tool": { "type": "web_search_20260318", "name": "web_search" } } } }
]
```

| Field | |
|---|---|
| `tool` | Added to the request's tools as is. |
| `maxUses`, `allowedDomains`, `blockedDomains` | JSON pointers into `tool` where the extension's options go: the uses per turn and the domain lists. An option without a pointer isn't sent. With both lists set, only the allowed one is sent, since some providers reject both. |
| `request` | Merged into the request body: objects key by key, arrays appended. For a flag the tool needs, such as Gemini's `toolConfig.includeServerSideToolInvocations`, or OpenAI's `include`. |

The names are `webSearch` and `webFetch`. The built-in files map them like this:

| Provider | `webSearch` | `webFetch` |
|---|---|---|
| Anthropic | `web_search_20260318` on Claude 4.6 and later (dynamic filtering), `web_search_20250305` before | `web_fetch_20260318`, `web_fetch_20250910` before |
| OpenAI | `web_search`, with `filters` for the domains and the consulted sources included | none |
| Gemini 3 and later | `google_search` | `url_context` |
| Bedrock, Inception, OpenRouter | none (Bedrock and Inception have no server tools) | none |

What they do shows in the transcript as tool rows ("Searched: … · 5 results", with the pages as links), and the pages an answer cites are linked under it. Their results stay in the history in the provider's own format (Claude's `server_tool_use` and `web_search_tool_result` blocks and citations, OpenAI's `web_search_call` items, Gemini's tool call parts) and go back to that provider only; other providers never see them. A turn the server pauses during a long search (`pause_turn`) is resumed by sending the paused reply back as it is.

## Keys

Keys are saved per provider in `~/.muon/config.json` (readable only by you). A key command comes first, then a saved key, then the `auth.env` variable, then, for providers with `auth.aws`, the AWS credentials.

### Keys from a command

A provider's key can come from a command that prints it: a password manager, a vault, or a company script that trades a sign-in for a short-lived token. It's the same idea as Claude Code's `apiKeyHelper`, and a script written for that works unchanged. Set it in Settings → Providers → **Key from a command…**, or in `settings.json`:

```json
{
  "auth.command": "op read op://Work/Anthropic/credential",
  "auth.commands": {
    "openai": "security find-generic-password -s openai-api-key -w",
    "bedrock": "~/bin/bedrock-token"
  },
  "auth.commandTtlSeconds": 300
}
```

| Setting | |
|---|---|
| `auth.command` | Anthropic's command, like `apiKeyHelper`. |
| `auth.commands` | Every other provider's, by provider id. A provider from an extension other than `muon.providers` is `<extension id>/<provider id>`, the slot its saved key uses. Anthropic isn't allowed here, so its command is only ever in one setting. |
| `auth.commandTtlSeconds` | How long a key is used before the command runs again: 300 (five minutes) by default, `0` to run it for every request. |

How it runs:

- **When.** On the first request, again once the TTL is up, and again at once when the provider answers 401 or 403, after which the request is sent once more. A second refusal fails the request. Requests that need a key while the command runs wait for that run instead of starting their own, so it runs at most once at a time per provider.
- **How.** In `/bin/sh -c`, without startup files, from your home folder, with the PATH Muon took from your login shell at launch (minus relative entries), without any provider key in its environment, and with `MUON_PROVIDER` set to the provider's id, so one script can serve several. It gets 30 seconds.
- **What counts.** Its standard output, trimmed: one line of visible ASCII up to 16 KB. Its error output is never read, since scripts that trace (`set -x`) print the key there. The key goes in the provider's `auth.header` with its `prefix`, like a saved key. Claude Code sends its helper's output as both `x-api-key` and `Authorization: Bearer`; Muon uses only the header the provider file names, so for a gateway that reads `Authorization`, override the provider file's `auth`.
- **Failures.** A non-zero exit, a timeout, empty output, or more than a key fails the request with a message that names the command and how it ended, never what it printed.
- **Where the key goes.** Memory only. It's never written to `config.json`, `settings.json`, thread logs or Muon's logs. A command wins over a saved key, the environment variable and AWS credentials; Settings shows "From a command" and says so.
- **Test.** Settings runs the command once and shows `Got a key (sk-…abcd)`, or the error. Nothing is kept.

Where a command may come from: it runs code, so only your own `~/.muon/settings.json` and your organization's `managed.json` can set one. A project's files (`.muon/`, `.claude/settings.json`'s `apiKeyHelper`), a repository, an extension (even with `settings:write`) and a shared host never can. Settings shows each command and where it comes from, and changing it is an explicit Save.

For a company, IT sets the command in `managed.json` and locks it (see [teams.md](multiplayer/teams.md#managed-settings)):

```json
{
  "settings": {
    "auth.command": "/usr/local/bin/acme-llm-token anthropic",
    "auth.commands": { "openai": "/usr/local/bin/acme-llm-token openai" }
  },
  "lock": ["auth.command", "auth.commands"]
}
```

A locked command shows in Settings with "Set by your organization", can be tested, and can't be changed or removed. An unlocked one is a default: a person's own `auth.commands` replaces the organization's whole map.

## Amazon Bedrock

Bedrock is built in. Claude models go through InvokeModel with the same request Muon sends Anthropic, so adaptive thinking, effort, tools, images, PDFs, prompt caching (including the one-hour cache) and server-side compaction work as they do there. Other models (Llama, Mistral, Nova, DeepSeek, Qwen, gpt-oss and the rest) go through the Converse API, with tools, images, PDFs and reasoning; what each one supports is up to the model.

### Signing in

Either works; a Bedrock API key is used when there is one.

- **AWS credentials.** Muon finds them the way the AWS CLI does: `AWS_ACCESS_KEY_ID`/`AWS_SECRET_ACCESS_KEY`/`AWS_SESSION_TOKEN`, then the profile in `AWS_PROFILE` (or `default`) from `~/.aws/config` and `~/.aws/credentials`, including IAM Identity Center (SSO), `aws login`, role chains and `credential_process`, then web identity and container credentials. With SSO, run `aws sso login --profile <name>` first; Muon refreshes the short-lived credentials itself until the SSO session ends. Settings shows where the credentials come from.
- **A Bedrock API key.** Create one in the Bedrock console (API keys) and paste it into Settings → Providers → Amazon Bedrock, or set `AWS_BEARER_TOKEN_BEDROCK`. Short-term keys work only in the region they were made in.

The region comes from `AWS_REGION`, then the profile's `region`. Apps opened from the Dock or Finder don't see variables set in your shell, so to use a profile other than `default` or to pick a region, override the built-in file with `~/.muon/providers/bedrock.json`:

```json
{
  "id": "bedrock",
  "name": "Amazon Bedrock",
  "api": "bedrock",
  "baseUrl": "https://bedrock-runtime.{region}.amazonaws.com",
  "region": "eu-west-1",
  "auth": {
    "env": "AWS_BEARER_TOKEN_BEDROCK",
    "header": "Authorization",
    "prefix": "Bearer ",
    "aws": { "service": "bedrock", "profile": "work" }
  },
  "preferred": ["*anthropic.claude-opus-*", "*anthropic.claude-sonnet-*"]
}
```

An override replaces the whole built-in file, so copy its `modelHints` from `src-tauri/resources/extensions/muon.providers/providers/bedrock.json` to keep thinking, PDFs and context windows for Claude.

### Permissions

The IAM identity (or the one a Bedrock API key belongs to) needs:

- `bedrock:InvokeModelWithResponseStream` (Converse streaming uses the same action), on the inference profile and on the foundation model in every region the profile routes to;
- `bedrock:ListFoundationModels` and `bedrock:ListInferenceProfiles`, to list models;
- `bedrock:CallWithBearerToken`, for API keys.

The models must also be enabled for your account in the Bedrock console's model access page; Anthropic's models may first ask for a short use-case form.

Without the list permissions Muon can't find models. List the ones to offer instead, with `"modelList": "none"` and `"models": ["us.anthropic.claude-opus-5-5"]` in an override.

### Model ids

Most current models can only be called through a cross-region inference profile, whose id is the model's with a geography in front: `us.anthropic.claude-opus-5-5`, `eu.…`, `apac.…`, `global.…`. Muon lists each model once, under the profile for your region's geography, else the global profile, else the model's own id where it takes on-demand calls. Models are addressed as `bedrock:us.anthropic.claude-opus-5-5`.

### What's different on Bedrock

- Claude gets no server-side refusal fallbacks; Bedrock doesn't offer them.
- Prompt caching uses explicit breakpoints (the system prompt and the end of the conversation), since Bedrock has no automatic caching. Converse requests aren't cached.
- Claude's tool calls arrive whole rather than streamed, since some Claude deployments on Bedrock reject eager tool input streaming.
- Converse requests leave the output limit to the model unless a hint sets `maxOutputTokens`, because limits differ widely between models and asking for more fails.
- Server tools (web search, web fetch, code execution) and Message Batches aren't on Bedrock: Claude there gets no web search, and search results from Claude on Anthropic are left out of what Bedrock is sent.

## Inception

Inception serves the Mercury models through Chat Completions at `https://api.inceptionlabs.ai/v1`. Mercury is a diffusion model: it refines a whole block of text at a time, so a reply streams in large pieces. Get a key at [platform.inceptionlabs.ai](https://platform.inceptionlabs.ai/dashboard/api-keys), or set `INCEPTION_API_KEY`.

- Mercury 3, 2.5 and 2 are offered, best first. Mercury Decide and Mercury Edit are for other endpoints and are hidden.
- Muon sends the effort as `reasoning_effort` (`low`, `medium` or `high`). Inception's `instant` effort has no Muon equivalent. Without an effort, Mercury 3 uses `low` and the older models use `medium`.
- Mercury reads text only. Images and PDFs are replaced by a short note.
- Inception does not send its reasoning by default, so no thinking shows in the transcript.
- Inception stops its API after 28 December 2026. See [the wind-down notice](https://docs.inceptionlabs.ai/support/wind-down).

## Example: Ollama

A local server needs no key. Ollama lists its models at `/v1/models`.

```json
{
  "id": "ollama",
  "name": "Ollama",
  "api": "openai-chat",
  "baseUrl": "http://localhost:11434/v1",
  "auth": null,
  "preferred": ["qwen3-coder*"],
  "modelHints": [
    { "match": "qwen3-coder*", "contextWindow": 262144 },
    { "match": "*vl*", "images": true }
  ]
}
```

Models are then available as `ollama:qwen3-coder:30b` and so on. Model ids may contain colons; the provider id ends at the first one.

## Example: OpenRouter

OpenRouter is built in. This copy shows the format, for example to route through your own key with a different name or attribution header.

```json
{
  "id": "openrouter",
  "name": "OpenRouter",
  "api": "openai-chat",
  "baseUrl": "https://openrouter.ai/api/v1",
  "auth": { "env": "OPENROUTER_API_KEY", "header": "Authorization", "prefix": "Bearer " },
  "headers": { "X-OpenRouter-Title": "Muon" },
  "balance": { "path": "key", "remaining": "/data/limit_remaining", "limit": "/data/limit", "used": "/data/usage" },
  "preferred": ["anthropic/claude-opus-*", "openai/gpt-*-sol"]
}
```

## How a conversation moves between providers

A thread can switch models at any point. The conversation is stored in one format (Anthropic Messages content blocks), and each `api` translates it to and from its own:

- Tool calls and results become `function_call` / `function_call_output` items, `tool_calls` and `tool` messages, or `functionCall` / `functionResponse` parts. Images in tool results go along where the API takes them: in the output itself for Responses and Gemini, and in a following user message for Chat Completions.
- State that only one provider understands is kept in a `muon_provider_state` block tagged with the provider's id, and only that provider ever sees it. This covers OpenAI's encrypted reasoning items and web search calls, Gemini's thought signatures and server tool parts, and OpenRouter's `reasoning_details`. Anthropic thinking is dropped for other providers in the same way, and so are Claude's server-tool blocks and citations: a reply holding them carries a state block naming the provider that wrote them, and any other provider, Anthropic-format ones included, gets the reply without them.
- Compaction: Claude compacts on the server. For other models (and Claude where the API doesn't offer it), Muon compacts before a request whose prompt would pass `context.compactAtTokens` or 80% of the model's context window: the provider's fast model (with smart models on, else the thread's model) summarizes everything before the last few turns, and a `compaction` block with the summary is appended to the history, followed by copies of the kept turns. Nothing is removed from storage. Every provider gets the history from the last compaction on, starting with its summary; for Claude, Muon's own summaries become a user message, since the API didn't write them. If summarizing fails twice, the oldest turns are dropped with a notice instead.
- Smart compaction (`context.smartCompaction`, on by default) picks better moments than the limit: before a turn once the prompt is past 85% of it, and past 60% after a pause longer than the prompt cache lasts or once three tasks are done since the last compaction. Old tool outputs are cleared before anything is summarized: Claude clears them on the server (context editing, `clear_tool_uses_20250919`, keeping the latest six and the outputs of `ask_user`, `task` and `tasks`, in batches of at least 20k tokens); for other models Muon records the batch in the history and translators send a one-line stub in place of each output (batches of at least 8k tokens), so requests keep their cached prefix. The task list is added to every summary Muon writes, word for word.

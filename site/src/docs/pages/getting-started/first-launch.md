# First launch

The first time Muon opens, it asks for three things: a model provider, how much agents may do on their own, and a project to start with. It takes about a minute.

## 1. Welcome

A short overview of what Muon does. Click **Get started**, or press Return.

## 2. Use the models you like

Pick a provider and paste an API key into **Paste API key**, then click **Continue**. Keys are stored on this Mac and used only to call that provider.

| Provider | Where to get a key | Environment variable |
|---|---|---|
| Anthropic | [console.anthropic.com](https://console.anthropic.com) | `ANTHROPIC_API_KEY` |
| OpenAI | [platform.openai.com](https://platform.openai.com) | `OPENAI_API_KEY` |
| Google Gemini | [aistudio.google.com](https://aistudio.google.com) | `GEMINI_API_KEY` |
| OpenRouter | [openrouter.ai](https://openrouter.ai) | `OPENROUTER_API_KEY` |
| Inception | [platform.inceptionlabs.ai](https://platform.inceptionlabs.ai) | `INCEPTION_API_KEY` |
| Amazon Bedrock | Your AWS account | AWS credentials, or `AWS_BEARER_TOKEN_BEDROCK` |

If Muon already sees one of these variables, it says "Found … in your environment" and you can continue without pasting anything. This step is skipped when a key is already set up.

> Apps opened from the Dock or Finder don't see variables set in your shell profile. Pasting the key is the dependable way.

## 3. You set the limits

Choose what agents may do without asking:

- **Auto-allow**: edit files and run commands without asking. This is the default.
- **Auto-edit**: edit freely, but ask before commands that aren't read-only.
- **Ask**: ask before every edit and command.

Pick a default model and effort too. Every thread can change all three later. See [Permission modes](/docs/concepts/permissions).

## 4. Open a project

Click **Open folder** and choose a folder with code in it, or **Later** to start from the start page instead. Git repositories get one branch per thread.

## Changing your key later

Open **Settings → Providers** (⌘,) and paste a key under the provider. A saved key is used before the environment variable. To add a provider that isn't listed, like Ollama or a company proxy, see [Providers](/docs/models/providers).

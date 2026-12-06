# Muon documentation

Muon is a desktop app for running coding agents. Each task gets its own thread, with its own agents, git branch and history, so you can run several at once and still see what each one is doing and when it's done.

![The Muon window: threads in the sidebar, a thread with its pinned process and task list, a browser panel and a dev server's output](shot:workspace "Threads on the left, a running thread in the middle, its browser and dev server on the right and below.")

## Start here

1. [Install Muon](/docs/getting-started/install) and open it for the first time.
2. [Go through the first launch](/docs/getting-started/first-launch): add a key for a model provider and choose your defaults.
3. [Open or create a project](/docs/getting-started/first-project).
4. [Start your first thread](/docs/getting-started/first-thread) and follow the agent while it works.

## What you need

- A Mac with Apple silicon. Muon doesn't run on Intel Macs, Windows or Linux yet.
- An API key from Anthropic, OpenAI, Google Gemini, OpenRouter or Inception, AWS credentials for Amazon Bedrock, or a local model server such as Ollama.
- git, for branches, checkpoints and forks. If `git --version` works in Terminal, you have it.

## How these docs are organized

| Section | What it covers |
|---|---|
| [Core concepts](/docs/concepts/threads) | Threads, subagents, branches, checkpoints, permissions, artifacts and Done |
| [Working with agents](/docs/agents/composer) | Sending messages, answering questions, tasks, processes, scheduling and memory |
| [Models](/docs/models/providers) | Providers, smart models and keeping costs down |
| [Workspace](/docs/workspace/dock) | Panels, layouts, ⌘K and settings |
| [Extensions](/docs/extensions/overview) | What extensions add, the built-in ones, and writing your own |
| [Beyond this Mac](/docs/remote/runners) | Running threads on another machine, and agents that live elsewhere |
| [Multiplayer](/docs/multiplayer) | Sharing a project with other people (experimental) |

The source and the design documents behind these pages are on [GitHub](https://github.com/tobischw/muon).

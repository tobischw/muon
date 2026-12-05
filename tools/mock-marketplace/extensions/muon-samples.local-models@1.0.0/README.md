# Local models

Adds Ollama and LM Studio as model providers. Agents then run on models on your own machine: no key, no cost, and nothing leaves your computer.

## Try it (30 seconds)

1. Start a local server: `ollama serve` and `ollama pull qwen3-coder:30b`, or start the server in LM Studio's Developer tab with a model loaded.
2. Install **Local models** from the Extensions tab.
3. Open the model picker in a thread. Ollama and LM Studio list the models your server has, for example `ollama:qwen3-coder:30b`.
4. Pick one and send a message.

## Settings

| Key | Default | |
|---|---|---|
| `localModels.ollamaUrl` | `http://localhost:11434` | Ollama's address, without `/v1`. |
| `localModels.lmStudioUrl` | `http://localhost:1234` | LM Studio's address, without `/v1`. |

Change these to use a server on another machine on your network. The providers pick up the new address when they reload.

## How it works

`providers/ollama.json` and `providers/lmstudio.json` are ordinary provider files in the format described in Muon's `docs/providers.md`: the `openai-chat` API, no auth, and the model list from `GET /v1/models`. `${setting:…}` in `baseUrl` is replaced with the setting's value when the extension loads. The hints mark which models reason, see images, and how long their context is.

Pick tool-capable models. Agents need tool calls; models that can't make them answer in plain text only.

## Not built yet

The design (§20) also gives this extension a panel that shows which models are pulled, with a "Pull model" button. That needs the code tier (sandboxed panels, `network:http://localhost:11434` and `shell`), which is a later work package. Until then, use `ollama pull <model>` in a terminal.

## Models panel

⌘K "Local models: Show local models" lists the models Ollama has pulled, with their sizes (`network:http://localhost:11434`). "Pull model" runs `ollama pull <name>` in the active thread's worktree (the `shell` permission), so its progress shows in the thread's Processes panel. If you point `localModels.ollamaUrl` somewhere else, the panel says it isn't allowed to connect there; the providers still work.

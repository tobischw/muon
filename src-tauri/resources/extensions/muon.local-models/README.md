# Local models

Statistics for the models that run on your own machine: what each call took, what it used, and what Ollama is holding in memory. Built into Muon and on by default.

## Using it

- ⌘K "Local models: Show local models" opens the panel. It shows the models on this machine, the calls each one made, and the memory Ollama reports.
- The background page listens to every model call and keeps a log of the last 500. The panel reads that log and the memory Ollama reports.
- To change where Ollama listens, go to Settings → Extensions → Local models and set the Ollama URL.

## Settings

| Key | Default | |
|---|---|---|
| `localModels.ollamaUrl` | `http://localhost:11434` | Where Ollama listens, without /v1. |

## How it works

- `main.html` runs in the background. It listens to `modelCall` events and keeps a log of the last 500 calls in `muon.storage`.
- `panel.html` reads that log and the project's agents, and asks Ollama for the models it has pulled and the ones it is holding in memory.
- `stats.js` holds the bookkeeping, shared by both pages and tested in `tools/mock-marketplace/test/demos/local-models.test.mjs`.
- Memory comes from Ollama's `/api/ps` endpoint, which lists the models it is holding and how much memory each takes. If Ollama isn't running, the panel shows the call statistics without memory.

Permissions: `agents:read` (model calls, never message text) and `network:http://localhost:11434` (to read Ollama's endpoints).

It replaces the `muon-samples.local-models` sample. If you installed that, it's turned off; uninstall it from Extensions. Its provider files stay with the sample and go when you uninstall it.
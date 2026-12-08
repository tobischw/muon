# Built-in extensions

Muon ships with these extensions, all on by default. Each can be turned off, globally or for one project, but not uninstalled. They update with the app.

| Extension | What it does |
|---|---|
| **Model providers** | Anthropic, OpenAI, Google Gemini, Inception, OpenRouter and Amazon Bedrock, and the model profiles for smart models. |
| **Themes** | Muon's default theme, five other color themes, and the editor themes. |
| **Building** | Muon's defaults for how agents write and build web interfaces, and the writing styles. |
| **Guardrails** | Blocks destructive shell commands and writes to secret files, with a reason the agent sees. |
| **Stack presets** | Permission presets for Node, Rust and Python projects, suggested when a project uses them. |
| **Layout profiles** | Panel layouts for websites, games, backends, reviews, writing and many agents at once. |
| **Web research** | Lets agents search the web and read pages through your model provider, with a skill for when to look things up and how to cite sources. |
| **MCP setup** | Teaches agents how to find, add and check MCP servers when you ask to connect a service such as Linear, GitHub or a database. |
| **PR helper** | Opens a GitHub pull request from a thread, with a description the agent writes from the diff. It pushes the work to a branch named for the thread, like `feature/fix-login-redirect`, through Muon's [Create branch](/docs/workspace/git#create-branch) dialog, and never force-pushes. A thread with an open pull request shows a mark on its row, and **Open PR** is in a thread's right-click menu. Uses the `gh` command. |
| **Cost guard** | What your agents spend, per thread and model, with today's total in the title bar and an optional daily budget. |
| **Ticket board** | Every thread's task list on one kanban board. Drag cards between columns; the agent sees your changes. |
| **Sharing presets** | Four ways to [share a project](/docs/multiplayer/sharing#presets) in one pick: pairing, a small team, review only, and a demo or class. |
| **Runner profiles** | Defaults for [setting up a runner](/docs/remote/runners#profiles) with `muon-runner up`: a personal server, a team server and a CI box. |

Their ids start with `muon.`, a prefix only built-in extensions may use, so nothing from a marketplace can pose as one.

## Turning one off

Open **Extensions** (⌘⇧X), find it under **Installed**, where built-in ones are listed last, and choose **Disable**, or **Disable for this project**. Threads already running keep what they had; new threads don't get it.

To rule out extensions while tracking down a problem, turn on **safe mode** with the shield button in Extensions: only built-in extensions run. Or launch Muon with:

```sh
open -a Muon --env MUON_SAFE_MODE=1
```

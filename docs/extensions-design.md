# Muon extensions: design

Status: design, not built. Start implementing after the providers rewrite, drag-and-drop attachments, per-agent task lists and tab pinning have landed (see [Implementation plan](#15-implementation-plan)).

An extension is a folder with a `muon-extension.json` manifest and the files it names. Most extensions are data only (skills, instructions, providers, MCP servers, commands, settings, themes, preview mappings, permission presets) and Muon renders and runs everything they contribute. A few also bring UI code, which runs in sandboxed iframes and reaches Muon only through a postMessage API that checks permissions. There's one format for bundled, marketplace and local development extensions.

---

## 1. Decisions at a glance

| Question | Decision | Why |
|---|---|---|
| Manifest | `muon-extension.json`, JSON, `manifestVersion: 1` | JSON is Muon's config standard, and a dedicated file avoids overloading `package.json` (which most extensions won't have). |
| Id | `publisher.name`, lowercase; the `muon.` publisher is reserved for bundled extensions | This is VS Code's scheme. The reserved prefix copies bb's `bb--` rule so a community extension can't pose as a built-in. |
| Compatibility | `engines.muon` is a semver range checked against the app version | Muon ships its API and app together, so a separate SDK version (as bb has) would be one more number to keep in step. |
| Contributions | Declarative first. UI code is allowed only in rectangles Muon hands out (panels, previews, a hidden background page). | Inline chrome (composer buttons, status text, palette entries) stays declarative, so Muon draws it in its own black-and-white style. |
| UI code isolation | **Sandboxed iframes** (`sandbox="allow-scripts"`, opaque origin) served from a `muon-ext://` scheme, talking to the host over a permission-checked postMessage API | The main webview can call every engine command, including ones that run shell commands or switch permissions to Auto-allow, and its CSP is `null`. Marketplace code mustn't run there. |
| Engine-side code | None in-process. Tools come only from **MCP servers** (separate processes). | MCP is the standard, keeps crashes and memory out of the engine, and needs no embedded JS or WASM runtime. |
| MCP | Extensions can declare MCP servers using Claude Code's `.mcp.json` shape. Muon gets an MCP client (`rmcp`). | Muon has no MCP support today (`grep -ri mcp` finds nothing), and MCP is how tools get added. |
| Where extensions live | Installed globally in `~/.muon/extensions/<id>@<version>/`. Projects can only *recommend* extensions and turn them on or off for that project. | Opening a cloned repo must never run code from it. |
| Packaging | One `.tgz` per version, with a sha256 recorded in the index and checked before extraction | A single tarball is simple and reproducible, and `flate2` and `tar` are small crates. |
| Marketplace | A **static index** (`/v1/index.json` plus per-version files), cached by the engine and searched in Rust | It can be hosted on any static host or GitHub Pages, as bb's marketplace is. The mock is a static file server plus a packer. |
| Network | All marketplace traffic goes through the engine (reqwest), never the webview | That gives one place for caching, size caps, hash checks and loopback-only plain `http`. |
| Built-ins that move | `muon.building` (web-ui skill and writing styles) and `muon.providers` (every built-in provider definition except Anthropic) | Both are pure data today, and moving them deletes special cases from core. Mermaid, the screenshot tool, widgets and the default theme stay in core (see §13). |

---

## 2. What we borrowed

### bb (github.com/get-bb/bb, MIT)

Files read:
- Plugin manifest: `apps/server/src/services/plugins/manifest.ts`. A `bb` block in `package.json` declares `server`, `app`, `host`, `skills`, `themes` (CSS plus `codeTheme`), `experimental_providers` and `branding`, and `engines.bb` / `engines.bbPluginSdk`.
- SDK version policy: `.github/workflows/check-plugin-sdk-version.mjs` (CI fails when the SDK surface changes without a version bump) and `apps/server/src/services/plugins/sdk-compat.ts` (pre-1.0, a range is read as a floor within the major version).
- Marketplace: `.github/workflows/marketplace-v2-live.yml` (a nightly parse of the live index against the published schema), `apps/web/public/schemas/marketplace-v2.schema.json` (a static JSON index with categories, collections and entries; each entry has a `source` of npm or git), `apps/server/src/services/plugin-catalog/marketplace-http.ts` (https only, no credentials, 8 MB and 128 MB caps, stall timeouts) and `apps/server/src/services/plugins/install-sources.ts` (sha256 of installed artifacts).
- Built-ins as plugins: `apps/server/src/services/plugins/builtin-registry.ts` (about 50 bundled plugins with `defaultEnabled`), `packages/bundled-plugins/build.ts`, `docs/official-plugin-release-process.md` and `plugins/bb-official.json`. Providers (`plugins/provider-claude-code`, `provider-codex`), MCP (`plugins/mcp`), skills, marketplace, Monaco, PDF preview, git and themes are all plugins.
- Frontend runtime: `apps/app/src/lib/plugin-frontend.ts` loads app bundles with a dynamic `import()` into the main page. `apps/app/.ladle/plugin-runtime.ts` and `plugin-app-module.ts` install one shared runtime on `globalThis.__bbPluginRuntime`. `packages/plugin-sdk/README.md` says plainly that "Content scripts are trusted same-origin page code, not a sandbox."
- Slots: `apps/app/src/lib/plugin-slots.ts` defines about 40 slot kinds: homepage sections, settings, nav panels, tabs, composer customizations, sidebar footer items, thread header, rails, file openers, diff and code renderers, message actions, palette actions, provider icons and more. Their React hosts are in `apps/app/src/components/plugin/*`.
- Resilience: `apps/app/src/components/plugin/PluginSlotMount.tsx` (each slot has its own crash boundary), `apps/app/src/hooks/usePluginSafeModeCommands.ts` (safe mode) and `PluginInstallJobsHost.tsx` / `PluginUpdateJobsHost.tsx` (install and update jobs with progress).
- Agent enrichment: `examples/plugins/agent-enrichment/server.ts` (tools, skills and instructions chosen per context) and `examples/plugins/composer-customization/app.tsx` (composer actions, plus-menu, banners and rich-text effects).

| What bb does well, and we take | What we avoid |
|---|---|
| Bundled extensions use the same format as third-party ones, with a reserved id prefix. | Frontend plugins as trusted ES modules in the main page. bb is self-hosted; Muon's main webview can run shell commands. |
| Skills, themes and providers are declared in the manifest and read without running code. | Server plugins that run arbitrary Node inside the server process. |
| A crash boundary per contribution, and safe mode. | Slot sprawl (about 40 kinds, many marked `experimental_`, a 315 KB `app-contract.ts`) and *replacement* slots that let a plugin swap out core UI. |
| Install and update jobs with progress, and sha256 hashes. | A required TypeScript build toolchain (`bb plugin build`) even for small plugins. |
| A static JSON index with a JSON Schema and live validation in CI. | npm and git install sources, whose installs resolve dependencies and are hard to pin. We use one tarball and its sha256. |
| Hardened marketplace fetching (caps, timeouts, no credentials). | |

### VS Code and Open VSX

We take:
- the `contributes` block (declarative first);
- *implicit* activation from contributions (VS Code has done this since 1.74), rather than hand-written `activationEvents`;
- `engines` ranges and `publisher.name` ids;
- the extension page layout (README, Feature Contributions, Changelog, version history);
- the split between Disable and Disable (Workspace);
- recommendations in a project file (`.vscode/extensions.json` there, `.muon/extensions.json` here);
- Install from VSIX (Install from file here) and `--disable-extensions` (safe mode here);
- Open VSX's per-version sha256 resource and its plain GET paths.

We leave out:
- the extension host process, which gives every extension full Node access and no isolation;
- the gallery's POST `extensionquery` API with its filter and flag bitmasks;
- VSIX/OPC packaging with XML manifests;
- server-side search, since a static index with local search is enough for now (§11).

---

## 3. Terms

- **Extension**: a folder containing `muon-extension.json`.
- **Source**: `bundled` (embedded in the binary), `marketplace`, `file` (a local `.tgz`) or `dev` (a linked folder that is hot-reloaded).
- **Contribution**: one entry under `contributes`.
- **Code extension**: an extension with any `entry` or `main` file, which means it runs UI code (§7).
- **Effective set**: the extensions active for a given project after global and per-project enablement and safe mode are applied.

---

## 4. Manifest

File: `muon-extension.json` at the root of the extension. Unknown top-level keys are an error, so typos surface. Paths are relative to the root, may not escape it, and may not point at symlinks.

| Field | Type | Req | Rules |
|---|---|---|---|
| `$schema` | string | no | `https://muon.dev/schemas/extension-v1.json`. A copy of the schema is checked in at `docs/schemas/muon-extension.schema.json`. |
| `manifestVersion` | `1` | yes | Bumped only for breaking manifest changes. |
| `id` | string | yes | `^[a-z0-9][a-z0-9-]{0,38}\.[a-z0-9][a-z0-9-]{0,63}$`. The part after the dot is the extension's **name**. The `muon.` publisher is allowed only for bundled extensions. |
| `version` | semver | yes | Prereleases are allowed. Build metadata is not. |
| `engines.muon` | semver range | yes | Checked against `CARGO_PKG_VERSION`. If it isn't satisfied, the status is `incompatible`. |
| `displayName` | string | yes | At most 40 characters. |
| `description` | string | yes | At most 200 characters, one sentence. |
| `icon` | string | no | Either `lucide:<name>` or the path of an `.svg` or `.png` file of at most 256 KB. It is always rendered in grayscale. |
| `categories` | string[] | yes | 1–3 of: `themes`, `skills`, `writing`, `providers`, `tools`, `commands`, `previews`, `permissions`, `panels`, `other`. |
| `keywords` | string[] | no | At most 10, each matching `^[a-z0-9-]{1,32}$`. |
| `publisher` | `{displayName, url?}` | no | The publisher's id is the part of `id` before the dot. |
| `license`, `repository`, `homepage` | string | no | URLs must use https. |
| `readme`, `changelog` | path | no | Default to `README.md` and `CHANGELOG.md` when those files exist. |
| `main` | path | no | An HTML background page, which makes this a code extension (§6, tier 3). |
| `activation` | `"lazy"` \| `"startup"` | no | Defaults to `lazy`. It only affects `main`. |
| `permissions` | string[] | no | Only what the extension's *code* calls need (§8). Declarative contributions imply their own permissions, which are computed at install and can't be under-declared. |
| `contributes` | object | yes | See §6. It may be empty only for a pure code extension. |

### Full example

```json
{
  "$schema": "https://muon.dev/schemas/extension-v1.json",
  "manifestVersion": 1,
  "id": "acme.web-kit",
  "version": "1.4.0",
  "engines": { "muon": ">=0.2.0 <0.4.0" },
  "displayName": "Web kit",
  "description": "Skills, commands and an MCP fetch tool for web app work.",
  "icon": "icon.svg",
  "categories": ["skills", "commands", "tools"],
  "keywords": ["react", "vite", "review"],
  "publisher": { "displayName": "Acme", "url": "https://acme.dev" },
  "license": "MIT",
  "repository": "https://github.com/acme/muon-web-kit",
  "main": "ui/background.html",
  "permissions": ["agents:read", "network:https://api.acme.dev"],
  "contributes": {
    "skills": ["skills/component-review", "skills/vite-upgrade"],
    "instructions": [
      { "id": "a11y", "file": "instructions/a11y.md", "roles": ["thread", "subagent"],
        "when": { "setting": "webKit.accessibilityNotes", "equals": true } }
    ],
    "writingStyles": [
      { "id": "terse", "title": "Terse", "description": "Short sentences, no preamble.", "file": "styles/terse.md" }
    ],
    "settings": [
      { "key": "webKit.accessibilityNotes", "title": "Accessibility notes",
        "description": "Remind agents to check focus, labels and contrast.", "type": "boolean", "default": true },
      { "key": "webKit.userAgent", "title": "Fetch user agent", "description": "Sent by the fetch tool.",
        "type": "string", "default": "muon-web-kit" }
    ],
    "mcpServers": {
      "fetch": {
        "command": "uvx", "args": ["mcp-server-fetch", "--user-agent", "${setting:webKit.userAgent}"],
        "requires": ["uvx"], "readOnlyTools": ["fetch"]
      }
    },
    "commands": [
      { "id": "install", "title": "Install dependencies", "category": "Web kit", "icon": "lucide:package",
        "shell": "pnpm install", "cwd": "thread" },
      { "id": "review", "title": "Review this branch", "category": "Web kit", "icon": "lucide:scan-eye",
        "prompt": "Load the component-review skill and review the changes on this branch." },
      { "id": "openMeter", "title": "Show bundle meter", "category": "Web kit", "panel": "meter" }
    ],
    "composerActions": [{ "command": "review" }],
    "permissionPresets": [
      { "id": "pnpm", "title": "pnpm project", "description": "Tests, lint and builds run without asking.",
        "commands": ["pnpm test *", "pnpm lint *", "pnpm build"], "detect": { "fileExists": "pnpm-lock.yaml" } }
    ],
    "previews": [
      { "extensions": ["mdc"], "as": "markdown" },
      { "id": "bundle-stats", "title": "Bundle stats", "extensions": ["stats.json"], "entry": "ui/stats.html", "priority": "option" }
    ],
    "panels": [
      { "id": "meter", "title": "Bundle meter", "icon": "lucide:gauge", "entry": "ui/meter.html", "scope": "thread" }
    ],
    "statusItems": [
      { "id": "size", "tooltip": "Bundle size of the active thread", "command": "openMeter" }
    ]
  }
}
```

---

## 5. Validation and problems

- Each extension is validated **as a whole**. Any manifest or file error gives it status `error`, and none of its contributions are active. That's predictable, and a dev extension shows the error right away after a hot reload.
- Runtime failures (an MCP server crashing, an iframe failing to load, a shell command failing) affect only that one contribution and are recorded as `runtimeProblems`. Other contributions keep working.
- Loader code returns `Result` and never panics. A problem is a readable string that names the field, e.g. `contributes.themes[0].light.colors.ring: "red; x: y" isn't a color`. This follows the style of `preferences.rs` problems.
- Size limits:
  - each `instructions` file is at most 8 KB, and all enabled extension instructions together at most 32 KB;
  - a skill's `SKILL.md` is at most 64 KB;
  - an unpacked extension is at most 100 MB and 5,000 files;
  - a `.tgz` is at most 20 MB.

---

## 6. Contribution points

### Tier 1: declarative, consumed by the engine

#### `skills`: string[]

These are paths to skill folders, each containing a `SKILL.md` in Claude Code's format (frontmatter `name` and `description` are both **required** here). They join `skills::discover` at the lowest precedence (§9).

```json
"skills": ["skills/code-review", "skills/release-notes"]
```

An extension with only `contributes.skills` is a **skill pack**, the way to share skills: `pack.mjs --skills` makes one from a folder of skills (docs/skills.md, "Sharing skills"). A skill folder may bundle any files; when one holds scripts, consent says so (`skills:scripts`, §18).

**Widget templates fold into skills.** A skill may include `widgets/*.json`, each a `show_widget` input. At install, these are checked with `engine/widgets/validate.rs` and any failure is a problem. Agents read them with `skill(name, file: "widgets/dashboard.json")`. So there's no new tool and no change to the cached `show_widget` description.

#### `instructions`: `{id, file, roles?, when?}[]`

Markdown appended to the system prompt.

```json
{ "id": "a11y", "file": "instructions/a11y.md",
  "roles": ["thread", "subagent"],
  "when": { "setting": "webKit.accessibilityNotes", "equals": true } }
```

- `roles` defaults to `["thread", "subagent"]`. Instructions never go to the context agent.
- `when.setting` must be a key the extension itself contributes. `equals` defaults to `true`.
- In `prompt.rs`, the block is rendered as `<instructions source="extension:acme.web-kit">…</instructions>`, after `<writing_style>` and **before** the user's custom instructions, so the user always has the last word. Blocks are sorted by extension id, so the prompt is byte-stable and prompt caching keeps working.

#### `writingStyles`: `{id, title, description, file}[]`

These are alternatives for the single `<writing_style>` block. The core setting `building.writingStyle` becomes an **enum** whose options are `none` plus `<extId>/<styleId>` for every contributed style. Its default is `muon.building/plain`. See §13 for how existing text is migrated.

#### `providers`: string[]

Paths to provider definition files in the **format owned by the providers rewrite** (`~/.muon/providers/*.json`; see `docs/providers.md` when it lands). The example below only illustrates; the samples must be updated to the final format.

```json
{ "id": "ollama", "name": "Ollama", "api": "openai-chat",
  "baseUrl": "${setting:localModels.ollamaUrl}/v1", "keyEnv": null,
  "models": [{ "id": "qwen3-coder:30b", "label": "Qwen3 Coder 30B", "contextTokens": 262144 }] }
```

- String values may use `${setting:<own key>}` and `${env:NAME}`. The registry substitutes them before passing the file to the provider loader. Every variable the file reads, `auth.env` included, needs `env:NAME` in `permissions` (§23).
- Extension providers appear in `ProviderSummary` with `builtIn: false` and a new `extensionId: string | null`.
- The built-in providers' ids are reserved: another extension that defines one gets a problem and stays off, and the built-in definition always wins. The `id` can't use variables.
- Keys are stored by core. A built-in provider's key is saved under its id; another extension's provider's under `<extension id>/<provider id>`, so a key is only ever sent to the provider it was entered for (§23).
- Implied permission: "Sends your prompts to `<host of baseUrl>`."

#### `mcpServers`: `Record<string, McpServer>`

The shape is copied from Claude Code's `.mcp.json`, so existing snippets can be pasted in.

```ts
type McpServer =
  | { command: string; args?: string[]; env?: Record<string, string>;   // stdio
      requires?: string[];       // binaries that must be on PATH, otherwise a problem such as "needs uvx"
      readOnlyTools?: string[];  // tools with Access::Read (never ask); every other tool is Access::Execute
      timeoutSeconds?: number;   // per call; default 120, max 600
      unlessProviderTool?: "webSearch" | "webFetch" }  // left out of threads whose model has this provider tool
  | { type: "http"; url: string; headers?: Record<string, string>;      // streamable HTTP
      readOnlyTools?: string[]; timeoutSeconds?: number };
```

How it runs:
- **Variables**: `${setting:<own key>}`, `${env:NAME}` (declared as `env:NAME` in `permissions`, §23) and `${extensionPath}`. Arguments go to the program directly, never through a shell, so substituted values are data. `${secret:NAME}` is resolved only for `user.mcp` (below).
- **Plain http**: an http server that sends headers, or whose URL names a variable, needs `https://`, except to `localhost` and loopback addresses. The same holds for project files and added servers.
- **Processes**: there's one client per (server, project), started lazily when the first thread in that project starts. An extension's stdio server (`user.mcp` included) runs in the user's home folder, so the repository's own config files (`.npmrc` and the like) don't steer `npx` or `uvx`; it gets the project as `MUON_PROJECT_DIR` and as its MCP `roots`. A project's own `.mcp.json` servers run in the project, as in Claude Code. It shuts down after 10 minutes with no running thread in the project, or when the extension is disabled, and on exit. A server that crashes is restarted up to 3 times in 60 seconds, then marked failed, with the last 2 KB of stderr shown on the extension page.
- **Tool names**: `mcp__<server>__<tool>`, as in Claude Code, sanitized to `^[a-zA-Z0-9_-]{1,64}$`. If two extensions use the same server key, the second becomes `<extName>_<server>`.
- **Caching**: a thread's tool set is captured when the thread starts, so tool definitions stay byte-stable. A `tools/list_changed` notification only affects threads started afterwards. Adding a server (below) is the one exception: running threads in the projects it covers load their MCP tools again at the start of their next turn, never mid-turn.
- **Output**: MCP text content becomes the tool result. The first image becomes `image_for_model`. Resources and prompts are not supported in v1.
- **Permissions**: `ProjectRules` gains `tools: Vec<String>` (e.g. `"mcp__fetch__fetch"`), so "Always allow" works for MCP tools. An MCP annotation such as `readOnlyHint` is **not** trusted. Only the manifest's `readOnlyTools`, which the user saw at consent, counts.
- **`unlessProviderTool`**: a thread whose model has that provider tool natively (see `providerTools`) doesn't get the server, and its runtime isn't set up for it. Web research's `fetch` uses `webFetch`, so with Claude or Gemini, which read pages themselves, uv is never installed. Decided when the thread's MCP tools are loaded, at its first step.
- Implied permission: "Runs `uvx mcp-server-fetch` on your computer" (the full command line is shown), or for HTTP servers, "Connects to `mcp.linear.app`." The detail also lists its headers and its `readOnlyTools`, and a change to any of them asks again (§23).

#### Adding MCP servers (amended 2026-12-05)

Besides extensions and hand-edited project files, servers are added in Muon, by the user or by an agent the user confirms. Both go through one engine operation, `add_mcp_server { projectId, add: { name, server, scope, secrets } }`:

- `server` is a Claude Code `.mcp.json` entry, checked by the same parser that reads project files (stdio or streamable HTTP; SSE is refused). The name must be free where it goes: a clash with an extension's server, a project file's server or another added server is an error, not a rename.
- **`scope: "project"`** writes the entry into the project's `.mcp.json`, creating it or merging into it (other entries, their order and the file's indentation are kept; no other file is touched). Writing it there is the user's approval of that exact definition, so it isn't asked again.
- **`scope: "allProjects"`** writes it into **`user.mcp`**, a local extension Muon keeps under `~/.muon/extensions/user.mcp@1.0.0/` with `source: managed`. It's enabled, listed on the Extensions page, and can be turned off or deleted like any installed extension; adding a server turns it back on. Each added server is recorded as its consent id (`mcp:<name>#…`) in its `granted`. Validation refuses the id `user.mcp` for anything Muon didn't write, dev links included. A server for all projects can't read one of Muon's own keys (the built-in providers' key variables, every provider's `keyEnv`, AWS credentials, saved keys): it would reach every project. Use a `${secret:NAME}` instead.
- **Secrets** never go into `.mcp.json` (it may be committed) or the manifest. Env and header values name them as `${secret:NAME}` (never args or the URL, which are shown wherever the server is listed), and the values go to `config.json` under the server they belong to: `mcpSecrets["<project id>/<server>"]` or `mcpSecrets["user.mcp/<server>"]`. A reference resolves only from its own server's entry, so another project's file or another extension naming the same secret gets nothing. A project server whose secret isn't saved on this machine (a teammate's checkout) shows as invalid. Deleting `user.mcp` deletes its servers' secrets. Saved secret values also count as protected keys for other project servers.
- **Agents** have `add_mcp_server { name, server, scope, reason }`, offered to threads (not subagents), like `schedule_thread`. It validates, then emits `mcpServerProposed`; the card shows what will run or connect, every env var and header with secrets marked, and the scope, and asks for each secret's value. **Add**, **Edit** (the same dialog as Settings, prefilled) or **Cancel** answer it through `resolve_mcp_server_proposal`, routed to the runner that owns the thread; `mcpServerProposalResolved` records the name it was added under, or none. No permission mode answers it, Auto-allow included, and the agent never supplies secret values: a literal value under a credential-looking env or header name is refused with a hint to use `${secret:NAME}`. A proposal that reads one of Muon's own keys is refused before the user sees it, and again if it comes back that way through Add. The card lists each header and env entry the way an approval does (`McpServerProposal.details`): which variables and secrets it sends, and where. The bundled `muon.mcp-setup` skill teaches agents where to find official install lines, stdio versus http, and checking the server afterwards.
- **When tools arrive:** a new tool changes the request's tool list, which comes first in the prompt and so re-sends the whole conversation uncached. Rather than pay that mid-turn, running threads covered by the new server reload their MCP tools at the start of their next turn (`ToolSet::reload_mcp_tools_next_turn`, checked by `load_mcp_tools` when `turn_start` is set). The agent's tool result says so: "Its tools are available from the user's next message". New threads get them right away.

#### `providerTools`: `(string | ProviderTool)[]`

Tools the model provider runs itself, by a generic name. Each provider file maps the name to its native tool (`serverTools`, see `docs/providers.md`); a provider without a mapping doesn't get the tool.

```ts
type ProviderToolName = "webSearch" | "webFetch";
interface ProviderTool {
  name: ProviderToolName;
  // Keys of the extension's own settings that hold the options:
  maxUses?: string;         // an integer setting: uses per turn
  allowedDomains?: string;  // a stringList setting: only these sites
  blockedDomains?: string;  // a stringList setting: never these sites (ignored while allowedDomains has sites)
}
```

```json
"providerTools": [
  { "name": "webSearch", "maxUses": "webResearch.maxUses", "allowedDomains": "webResearch.allowedDomains" },
  "webFetch"
]
```

- Every request of every agent in the project asks for them (agents limited to their own tools excepted); the translator adds the provider's native tools. Two extensions asking for the same name: the first by id wins.
- An unknown name, a name listed twice, or an option naming a setting that isn't the extension's own of the right type is a problem.
- When an extension turns on `webSearch` and a thread's provider has none, the thread shows "Web search isn't available with <provider>; web pages can still be read with fetch" (the second half only when a `webFetch` stand-in is there), the agent gets the same note in its next user message, and the extension's page lists it as a problem. A model switch that brings web search back tells the agent again.
- What the tools do shows as tool rows (`web_search` and `web_fetch`, with the pages in `ToolResult.links`), and citations as `AgentEvent::Cited`.
- Implied permission: "Lets agents search the web through your model provider; searches may be billed by the provider" (`webSearch`) and "Lets agents read web pages through your model provider" (`webFetch`).

#### `commands`: Command[]

```ts
interface Command {
  id: string;            // ^[a-zA-Z][a-zA-Z0-9]*$; the full id is "<extId>.<id>"
  title: string;         // shown in ⌘K as "<category>: <title>"
  category?: string;     // defaults to displayName
  icon?: string;         // "lucide:<name>"
  // Exactly one of these:
  shell?: string;        // run by the engine; see below
  prompt?: string;       // a message to the active thread (or a new one)
  panel?: string;        // open a contributed panel
  code?: string;         // delivered to the extension's `main` page (tier 3)
  // Options for shell:
  cwd?: "thread" | "project";   // default "thread": the active thread's worktree
  confirm?: boolean;            // show the command and ask before running; default false
  // Options for prompt:
  send?: boolean;               // false: put the text in the composer for editing; default true
}
```

- **Shell**: the engine runs the command with `bash -lc` and the timeout from `tools.commandTimeoutSeconds`. The environment includes `MUON_PROJECT`, `MUON_WORKTREE`, `MUON_THREAD`, `MUON_EXTENSION_PATH` and a `MUON_SETTING_<KEY>` per own setting. The command line is never substituted; see "Variables" in §18. On success the user sees a toast with the last line of output; on failure, a toast with the exit code. "Show output" opens a read-only dialog. Commands run only when the user picks them: they aren't tools, and agents can't invoke them.
- **Prompts** make agent macros possible with no code ("Review this branch", "Write release notes").
- Implied permission: "Runs `<shell>` when you choose `<title>`." Every command line is listed.

#### `settings`: Setting[]

These extend the registry in `preferences.rs`.

```ts
interface Setting {
  key: string;           // must start with "<name>." (e.g. "webKit.") and may not equal a core key
  title: string; description: string;
  type: "boolean" | "integer" | "number" | "string" | "enum" | "stringList";
  default: JsonValue;
  min?: number; max?: number;      // integer and number
  multiline?: boolean;             // string
  options?: { value: string; label: string; description?: string }[];   // enum
}
```

- These map one to one onto `SettingKind`. Their category is the extension's `displayName`. In Settings they appear under an "Extensions" heading below the core categories.
- Values live in `~/.muon/settings.json` with everything else.
- A key that belongs to a disabled extension is kept and shown as `"x" belongs to Web kit, which is disabled`. A key that belongs to no installed extension gets today's "Unknown setting" problem.

#### `themes`: Theme[]

```ts
interface Theme {
  id: string; title: string;
  light?: ThemeVariant; dark?: ThemeVariant;   // at least one; a missing variant falls back to Muon's
}
interface ThemeVariant {
  colors: Partial<Record<ColorToken, string>>;     // CSS colors: hex, rgb(), hsl(), oklch() only
  editor?: Partial<Record<EditorToken, string>>;   // hex only (Monaco needs hex)
}
type ColorToken = "background" | "foreground" | "card" | "card-foreground" | "popover" | "popover-foreground"
  | "primary" | "primary-foreground" | "secondary" | "secondary-foreground" | "muted" | "muted-foreground"
  | "accent" | "accent-foreground" | "destructive" | "border" | "input" | "ring"
  | "status-working" | "status-waiting" | "status-done" | "status-failed" | "status-idle"
  | `agent-${0|1|2|3|4|5|6|7}`;
type EditorToken = keyof Palette;   // the Palette interface in src/features/inspector/monaco/themes.ts
```

- A new UI setting, `appearance.colorTheme`, is an enum of `muon` plus `<extId>/<themeId>`. The existing `appearance.theme` setting (system, light or dark) still chooses which variant is used.
- Values are validated by a strict regex, so text like `;`, `}` or `url(` can't inject CSS.
- Mermaid already derives its colors from these tokens (`src/features/mermaid/theme.ts`), so it follows the theme with no extra work.
- Themes set colors only. The interface font is the `appearance.uiFont` setting: Inter, which ships with the app, or any installed font. The UI writes it to the `--ui-font` token (`src/features/preferences/ui-font.ts`), which extension frames and Mermaid also receive. Family names are filtered the same way as colors, so they can't inject CSS.

#### `editorThemes`: `{id, title, appearance, path}[]`

Code editor themes, each in a file of its own, so people can bring the themes they already use.

```json
"editorThemes": [
  { "id": "dusk", "title": "Dusk", "appearance": "dark", "path": "themes/dusk.json" },
  { "id": "meadow", "title": "Meadow", "appearance": "light", "path": "themes/meadow.json" }
]
```

- **Two formats, detected from the file.** A file with `base` is Monaco's own theme format (`base`, `inherit`, `rules: [{ token, foreground, background, fontStyle }]`, `colors`), applied exactly. Otherwise a file with `colors` or `tokenColors` is a VS Code color theme: `colors` and `tokenColors` (TextMate scopes) are used, `semanticTokenColors` is ignored, and the UI converts it for Monaco. The conversion is lossy because Monaco's tokens aren't TextMate scopes; the list of what's lost is at the top of `src/features/extensions/contributions/vscode-theme.ts`.
- **Validation.** The path stays inside the extension (no symlinks), the file is at most 512 KB, and it parses as JSON (JSONC is fine: comments and trailing commas are dropped). Monaco token colors are 6- or 8-digit hex, as Monaco requires; workbench and VS Code colors are `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`; font styles are `italic`, `bold`, `underline` and `strikethrough`. `include` and a `tokenColors` path to a `.tmTheme` aren't supported. A Monaco `base` or VS Code `type` that contradicts `appearance` is a problem.
- **Choosing.** The UI setting `editor.theme` is an open enum: `auto` (the default: Muon Light or Muon Dark from `muon.themes`, following the app's appearance, with the color theme's `editor` palette laid over it) or `<extId>/<themeId>`. A chosen theme is used in both light and dark mode.
- Implied permission: "Adds editor themes" (low).

#### `previews` (mapping form): `{extensions, as, language?}[]`

```json
{ "extensions": ["mdc"], "as": "markdown" }
{ "extensions": ["jsonl"], "as": "code", "language": "json" }
```

- `as` is a built-in `PreviewKind` (`markdown`, `html`, `svg`, `mermaid`, `image` or `code`).
- A mapping can only add file extensions that `KIND_BY_EXTENSION` doesn't already have. It can't override built-ins. (A code preview can do more; see tier 3.)
- `extensions` entries match the end of the file name, so `stats.json` is allowed.

#### `permissionPresets`: Preset[]

```ts
interface Preset {
  id: string; title: string; description: string;
  commands: string[];        // "Always allow" patterns, validated with the parser in permissions.rs
  allowEdits?: boolean;      // default false
  detect?: { fileExists: string };   // if the file exists in a project, the project overview suggests the preset
}
```

- Presets are **never applied automatically**. The user applies one from the extension page ("Apply to project…") or from a one-line suggestion in the project overview. Applying a preset adds its patterns to `rules/<project>.json`.
- A pattern that the existing rule parser wouldn't suggest is a problem. That includes a bare `*`, patterns with chaining or redirection, and patterns like `bash *`.

#### `layoutProfiles`: LayoutProfile[]

A dock arrangement that suits a kind of work: a browser beside the thread for a website, a terminal under it for a game.

```ts
interface LayoutProfile {
  id: string;              // local id; offered as "<extId>/<id>"
  title: string;
  description: string;     // one line on what changes: "Browser beside the thread, Source control behind it"
  spec: LayoutSpec;        // docs/schemas/layout-spec.schema.json
  detect?: { files: string[] };   // any one existing in the project makes the profile a suggestion there
}
```

- Profiles are **never applied automatically**. Muon suggests one (a dot on the panels button of the thread's group), and the user applies it or not; **Undo layout** puts the previous layout back.
- Threads always stay first in the left sidebar. A spec that puts `threads` anywhere else is a problem, as are splits deeper than 3, more than 6 groups or 16 panels, sizes outside (0, 1), and `detect` paths that leave the project.
- Implied permission (low): "Suggests panel layouts you can apply".

#### `modelProfiles`: ModelProfile[]

Which model serves each smart-models tier, possibly from different providers (docs/model-routing.md).

```ts
interface ModelProfile {
  id: string;              // local id; offered in agent.modelProfile as "<extId>/<id>"
  title: string;
  description?: string;
  tiers: {                 // at least one; a tier left out is served by the thread's own provider
    frontier?: Entry | Entry[];
    standard?: Entry | Entry[];
    fast?: Entry | Entry[];
  };
}
type Entry = string;       // "<providerId>:<model id glob>", e.g. "anthropic:claude-sonnet-*"
```

- An entry resolves to the newest model its provider lists that matches the glob, as a provider's own `tiers` do, so a new release in a family needs no update. The first entry whose provider has a key and lists a match serves the tier; otherwise the thread's own provider does.
- Profiles are data, applied only when the user picks one. Routing keeps its bounds: never above the parent's tier, never more expensive by listed price.
- Problems: an entry without a provider, a glob that doesn't compile, no tier named, an id used twice.
- Implied permission (low): "Adds model profiles: which models subagents use, possibly from other providers".

#### `sharingPresets`: SharingPreset[]

Ways to share a project in one pick, listed first in the share dialog (docs/multiplayer/teams.md).

```ts
interface SharingPreset {
  id: string;              // local id; offered as "<extId>/<id>"
  title: string;
  description: string;     // one line on who it's for
  role: "viewer" | "commenter" | "collaborator" | "approver" | "admin";
  inviteExpires: "1h" | "1d" | "7d" | "30d";
  uses?: number;           // 1 to 100, default 1
  turns?: "members" | "host";        // first share only
  floor?: "ask" | "autoEdit";        // first share only
  dailyBudget?: number;    // US dollars a day per person; only with turns "host"
}
```

- A preset holds only what the dialog offers by hand. `owner`, `fullAuto`, other expiries, more than 100 uses and a budget on members' keys are problems.
- Picking one fills the dialog; nothing is shared until the user copies the link or shows the code.
- Implied permission (low): "Adds ways to share a project: who you invite, for how long, and on whose keys".

#### `teams`: Team[]

An organization's team profile: relays, servers, presets to show first and defaults for new shares (docs/multiplayer/teams.md).

```ts
interface Team {
  id: string;              // local id; listed as "<extId>/<id>"
  name: string;            // 1 to 40 characters
  relays?: string[];       // wss:// (ws:// only to localhost)
  servers?: { name: string; url: string; hostKey: string }[];   // hostKey: Ed25519, base64url, 32 bytes
  presets?: string[];      // ids of this extension's own sharingPresets
  policy?: { turns?: "members" | "host"; floor?: "ask" | "autoEdit"; dailyBudget?: number };
}
```

- Relays are added after `multiplayer.relays` for registration and invites. A new share's policy is the dialog's choice, then the first team's value, then the setting, field by field.
- The engine reads teams only through `Engine::teams()` (command `list_teams`, `api.listTeams`).
- Capability `team:<id>#…` (group "Can change Muon"): "Adds Acme's relay and servers, and sets defaults for sharing". Its detail covers relays, servers with their keys, presets and policy, so changing any asks again.

#### `runnerProfiles`: RunnerProfile[]

Defaults for setting up `muon-runner` (docs/remote-runners.md §15.2). `muon-runner up` offers them, or takes `--profile <extId>/<id>`.

```ts
interface RunnerProfile {
  id: string;              // local id; listed as "<extId>/<id>"
  title: string;           // 1 to 40 characters
  description: string;
  projects?: string;       // "/…" or "~/…": where projects live
  turns?: "host" | "members";   // whose keys pay; host when left out
  dailyBudget?: number;    // per person, only with host
  sandbox?: boolean;       // a container or VM used for nothing else: admins may use terminals
  listed?: boolean;        // projects listed for the runner's members (a team server)
  providers?: string[];    // provider ids whose keys `up` asks for
  relays?: string[];       // wss:// (ws:// only to localhost)
  sharingPreset?: string;  // this extension's preset id, or "<extId>/<presetId>"
}
```

- A profile only applies on a runner whose owner picks it, so it can't change anything by being installed. The bundled `muon.runners` ships Personal server, Team server and CI box.
- The engine reads profiles through `Engine::runner_profiles()` (command `list_runner_profiles`, `api.listRunnerProfiles`, for Add a runner's command line). The runner's welcome names the picked profile, which Settings → Computers shows.
- Implied permission (low): "Adds runner profiles: defaults for setting up muon-runner on a server".

### Tier 2: declarative UI chrome, drawn by Muon

#### `composerActions`: `{command, icon?}[]`

An icon button in the composer's options bar runs the referenced command. Muon shows at most 2 per extension; the rest go into a "…" menu. The tooltip is the command's title.

#### `taskListActions`: `{command, title?, icon?}[]`

A small button next to an agent's task list, above its composer (`TaskDock`), runs the referenced command **for that agent**. It's how an extension links from the conversation to itself without core knowing about it (the ticket board's "Board" button).
- The command must be a `panel` command (the panel opens with `params: { agentId }`) or a `code` command (its handler gets `args: { agentId }`); `shell` and `prompt` commands are a problem.
- `title` is the button's text and defaults to the command's title; `icon` defaults to the command's. The tooltip is the command's title.
- Muon shows the first action of each extension, only while the agent has tasks.

#### `statusItems`: `{id, tooltip, command?}[]`

- Small monospace text at the right of the title bar, at most 24 characters, with no color.
- The text is **set by code**, with `muon.ui.setStatus(id, text)` from `main` or a panel. A status item therefore requires `main` with `activation: "startup"`, and until text is set, nothing is shown.
- Muon shows at most one status item per extension.

### Tier 3: UI code in sandboxed iframes

#### `panels`: `{id, title, icon?, entry, scope, placement?}[]`

- `entry` is an HTML file.
- `scope` controls what the panel follows: `"global"` (nothing), `"project"` (the tab's project) or `"thread"` (the workspace's active thread, like Files and Changes do today).
- `placement` is where the panel opens: `"sidebar"` also adds it to the activity bar (the `workspace.activityBar` setting) beside Threads, Files and Search, with its own icon; `"bottom"` opens it in the strip under the main content, with terminals; `"center"`, the default, in the main content beside the thread. Where the user drags it wins from then on.
- Panels become a new dock `PanelSpec`: `{ kind: "extension"; extensionId; panelId; threadId?; projectId? }`. They are standalone, so they can be opened from ⌘K "Show <title>", from a group's + menu and from the empty dock.

#### `previews` (code form): `{id, title, extensions, entry, priority}[]`

- The iframe gets the file in `context.file` as `{path, text}` for text kinds or `{path, base64}` for binaries, so it needs no `files:read` permission. It gets a new version whenever the file changes.
- `priority: "default"` makes it the default renderer for those file extensions, overriding built-ins. `"option"` lists it under the preview header's "Open with" menu.
- If two extensions both claim `default`, the one whose id sorts first wins and the other becomes an option. The user's choice in "Open with" is remembered per file extension in the UI setting `preview.associations`.

#### `main`: a background page

- A hidden sandboxed iframe, one per extension.
- With `activation: "startup"` it's created at app start. With `"lazy"` (the default) it's created the first time one of the extension's `code` commands runs.
- It's destroyed when the extension is disabled. It's used for status items, `code` commands and reacting to agent events.

### What engine-side code we don't allow

MCP covers tools. In v1 these are out on purpose:
- in-process native plugins (dylibs);
- an embedded JS or WASM runtime in the engine;
- hooks that rewrite messages, tool calls or permission verdicts;
- provider protocol code. Providers use the four built-in `ProviderApi` kinds, and a new kind is a core change.
- replacement slots;
- extensions that call other extensions.

Possible later: Claude Code-style declarative shell **hooks** (e.g. `afterEdit: "prettier --write ${file}"`), MCP resources and prompts (prompts map onto `prompt` commands), and project `.mcp.json` (see open questions).

---

## 7. Isolation model for UI code

**Decision: sandboxed iframes with a postMessage API. Extension code never runs in the main webview.**

Why:
- The main webview has unrestricted `invoke` access to every Tauri command. That includes `run_widget_command` (shell), `set_preference` (which could switch `agent.defaultMode` to Auto-allow), `resolve_permission` and `write_preferences_file`. The capability file (`src-tauri/capabilities/default.json`) grants all of these to the main window, and `tauri.conf.json` has `"csp": null`. An ES module from the marketplace loaded there could do anything the user can.
- Muon already sandboxes untrusted HTML this way (`FilePreview.tsx`, `ArtifactCard.tsx`: `<iframe sandbox="allow-scripts" srcDoc>`).
- iframes also contain crashes, CSS and memory leaks. Muon only has to style the frame around them.
- The cost is real. Extension code can't render inline inside Muon's own React tree and can't share its components. That's why every inline surface (composer buttons, palette entries, status text, theme application) is declarative and drawn by Muon. For a minimal, consistent UI, that's a benefit.

Mechanics:
- **Scheme**: in `src-tauri/src/extension_scheme.rs`, `register_asynchronous_uri_scheme_protocol("muon-ext", …)` serves `muon-ext://localhost/<id>/<version>/<path>` on macOS and Linux, and `http://muon-ext.localhost/...` on Windows. File reads go through `Engine::extension_asset(id, path)` in muon-core, which enforces containment and handles bundled extensions served from memory.
  - The SDK is served from `muon-ext://localhost/_sdk/{muon.js, muon.css, muon.d.ts}`.
- **Response headers** on every `muon-ext` document:
  ```
  Content-Security-Policy: default-src 'none'; script-src muon-ext: 'unsafe-inline'; style-src muon-ext: 'unsafe-inline';
    img-src muon-ext: data: blob:; font-src muon-ext:; connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'
  Access-Control-Allow-Origin: *        (module scripts load from an opaque origin)
  X-Content-Type-Options: nosniff
  ```
  `connect-src 'none'` means network access is possible only through `muon.net.fetch`, which needs a permission.
- **Frame**: `<iframe sandbox="allow-scripts" src="muon-ext://…">`. There's no `allow-same-origin`, so the origin is opaque and the frame has no access to cookies, `localStorage` or the parent's DOM. There's no `allow-popups`, `allow-top-navigation` or `allow-forms`, and `allow="clipboard-write"` is added only when that permission is granted.
- **IPC check**: WP-E must prove with a test page that `window.__TAURI_INTERNALS__` is undefined in the frame and that a `fetch("ipc://localhost/…")` from it fails. Tauri 2 rejects IPC from origins outside the capability's scope. If that test fails, Muon fails closed and loads no code extensions.
- **Bridge**: `src/features/extensions/host/bridge.ts`.
  - Messages are accepted only when `event.source === frame.contentWindow`.
  - The bridge knows the extension id from its own frame registry, never from the message.
  - It checks permissions before making any call.
  - Calls that reach the engine (`net.fetch`, `storage`, shell commands) pass the extension id again, and the engine checks again.
  - Each frame gets 50 calls per second and 1 MB per message.
- **Theme**: `muon.css` declares the token variables and styles `body`, buttons, inputs and tables to match Muon. The SDK applies the live token values and the `dark` class, and does so again on every theme change.
- **Resilience**: a frame that doesn't answer `init` within 10 seconds, or that throws during init, shows "This panel failed to load" with a Reload button, and the problem is recorded. The rest of the app is unaffected.

---

## 8. Host API for code extensions

The wire protocol is JSON-RPC-like:
- call: `{ muon: 1, id, method, params }`
- reply: `{ muon: 1, id, result }` or `{ muon: 1, id, error: { code, message } }`
- event: `{ muon: 1, event, data }`
- Error codes: `permission_denied`, `not_found`, `invalid`, `rate_limited`, `internal`.

Authors import the SDK: `import { muon } from "muon-ext://localhost/_sdk/muon.js"`. Types live in `_sdk/muon.d.ts`, and their source is `src-tauri/extension-sdk/muon.d.ts`.

```ts
export interface Muon {
  readonly extension: { id: string; version: string };
  /** Where this frame is mounted. Updated as the active thread changes for scope "thread" and "project". */
  readonly context: FrameContext;
  onContext(cb: (ctx: FrameContext) => void): Unsubscribe;

  agents: {
    list(filter?: { projectId?: string }): Promise<AgentSummary[]>;   // agents:read
    get(agentId: string): Promise<AgentSummary | null>;               // agents:read
    /** Status, activity, cost and spawn events. Text and tool events need transcripts:read. */
    onEvent(cb: (e: AgentEventLite) => void): Unsubscribe;            // agents:read
    transcript(agentId: string): Promise<TranscriptItem[]>;           // transcripts:read
    send(agentId: string, text: string, opts?: { mode?: "queue" | "steer" }): Promise<void>;  // agents:write
    startThread(opts: { projectId: string; prompt: string; model?: string }): Promise<string>; // agents:write
  };
  files: {
    list(threadId: string): Promise<string[]>;                        // files:read
    read(threadId: string, path: string): Promise<string>;            // files:read (worktree and artifact: paths)
  };
  ui: {
    toast(message: string, opts?: { kind?: "info" | "success" | "error"; description?: string }): void;
    openPanel(panelId: string, params?: Json): Promise<void>;          // own panels only
    openFile(threadId: string, path: string, line?: number): void;
    openAgent(agentId: string, opts?: { taskId?: number }): Promise<void>;  // agents:read; with taskId, scrolled to where that task last changed
    openUrl(url: string): Promise<void>;                               // http(s) only, where `links.openIn` says (usually Muon's browser panel); outside `network:` grants the user confirms the URL
    setTitle(title: string): void;                                     // this panel's tab title
    setStatus(itemId: string, text: string | null): void;              // own status items only
  };
  commands: { execute(commandId: string, args?: Json): Promise<Json> }; // own commands, plus the core allowlist below
  settings: {
    get<T extends Json>(key: string): Promise<T>;                      // own keys only
    set(key: string, value: Json): Promise<void>;                      // own keys only
    onChange(cb: (key: string, value: Json) => void): Unsubscribe;
  };
  storage: {                                                           // ~/.muon/extensions/.data/<id>/storage.json, max 1 MB
    get<T extends Json>(key: string): Promise<T | undefined>;
    set(key: string, value: Json): Promise<void>;
    delete(key: string): Promise<void>;
    keys(): Promise<string[]>;
  };
  net: {
    fetch(url: string, init?: { method?: string; headers?: Record<string, string>; body?: string })
      : Promise<{ status: number; headers: Record<string, string>; text: string }>;   // network:<origin>
  };
  clipboard: { writeText(text: string): Promise<void> };              // clipboard:write
  /** Only in `main`: a code command was chosen. */
  onCommand(name: string, cb: (args: Json) => Json | Promise<Json>): Unsubscribe;
}

export type FrameContext =
  | { surface: "panel"; panelId: string; projectId?: string; threadId?: string; params?: Json }
  | { surface: "preview"; previewId: string; threadId: string; file: { path: string; text?: string; base64?: string; version: number } }
  | { surface: "main" };

export interface AgentSummary {
  id: string; parentId: string | null; projectId: string; title: string;
  kind: "thread" | "subagent" | "context"; status: "working" | "waiting" | "done" | "failed" | "idle";
  activity: string | null; model: string; costUsd: number; startedAt: number; branch: string | null;
  color: number;      // 0–7, the --agent-<n> token
  archived: boolean;  // threads only: moved to Done
}
export type AgentEventLite =
  | { type: "spawned" | "status" | "finished"; agent: AgentSummary }
  | { type: "text"; agentId: string; text: string }                          // transcripts:read
  | { type: "tool"; agentId: string; name: string; title: string; ok?: boolean };   // transcripts:read
export type Unsubscribe = () => void;
type Json = null | boolean | number | string | Json[] | { [k: string]: Json };
```

Core commands that code can execute: `muon.newThread`, `muon.openSettings`, `muon.showPanel:<kind>`. Nothing else, and nothing that changes permissions or settings outside the extension's own namespace.

Added with the Git panel (2026-12-06):
- `muon.createBranch` (needs `shell`) takes `{ threadId?, name? }` and opens Muon's Create branch dialog for that thread (the active one by default), with the name prefilled from `name` or the thread's title. The user picks the name and where it goes and agrees to push it; the call resolves to `{ name, remote, local }`, or null if they cancel. The engine's rules apply: nothing is checked out, and a branch that exists is only moved when the thread made it and the user confirms.
- A `prompt` command's text may name `{{thread.title}}`, which becomes the title of the thread it goes to (empty when it starts one). The PR helper uses it to name a pull request's branch.

| Permission | Grants | Shown at consent as |
|---|---|---|
| *(always)* | toasts, own panels and status items, own settings and storage, `openUrl` (links outside its `network:` grants ask the user first), `openFile`, theme tokens | none |
| `agents:read` | `agents.list/get/onEvent` (no message text), `agents.tasks`, `ui.openAgent` | "See your agents and what they're doing" |
| `transcripts:read` | `agents.transcript`, plus text and tool events | "Read your conversations with agents" |
| `agents:write` | `agents.send`, `agents.startThread` | "Send messages to agents and start threads" |
| `files:read` | `files.list/read` in worktrees and artifacts | "Read files in your projects" |
| `network:<origin>` | `net.fetch` to that exact origin (scheme, host and port) | "Connect to api.acme.dev" |
| `clipboard:write` | `clipboard.writeText` | "Copy to your clipboard" |

Implied permissions from declarative contributions appear in the same list: instructions, providers, MCP servers, shell commands, presets, and "Adds N skills agents can load".

---

## 9. Merging with built-ins: precedence and conflicts

| Kind | Precedence (highest first) | When two collide |
|---|---|---|
| Skills | project `.muon/skills` > project `.claude/skills` (an agent's own worktree before the project's checkout) > `~/.muon/skills` > `~/.claude/skills` > extensions (sorted by id) > bundled | The higher one keeps the bare name. A lower **extension** skill is renamed `<extName>:<skill>` (still listed). A lower user or project skill is shadowed, and the Skills panel shows which one wins. A name turned off (`skills.disabled`, `skills.disabledInProjects`) isn't handed to the skill it shadowed. See docs/skills.md. |
| Instructions | Order in the prompt: CLAUDE.md / AGENTS.md, writing style, extension blocks (sorted by id), custom instructions, project context | No conflicts, because blocks are additive. The size budget is enforced, and an extension over it gets a problem and is skipped. |
| Writing style | Exactly one, chosen by `building.writingStyle` | Ids are namespaced, so there are no conflicts. |
| Providers | user file `~/.muon/providers/<id>.json` > extension > bundled | When two extensions share a provider id, the first by extension id wins and the other gets a problem. |
| MCP servers | n/a | A duplicate server key is renamed `<extName>_<server>`. |
| Commands | n/a | Ids are always qualified as `<extId>.<id>`. Titles may repeat, and ⌘K shows the category. |
| Settings | Core keys can't be contributed. Keys must start with the extension's name. | A name clash between two publishers (`a.tools` and `b.tools`) is a problem for whichever extension was installed later. |
| Themes | Exactly one, chosen by `appearance.colorTheme` | Ids are namespaced. |
| Previews | user's "Open with" choice > code preview with `priority: default` > built-in > mapping > code preview with `priority: option` | Between two `default`s, the first by id wins. |
| Presets | Applied only by the user, and merged as a union | n/a |

Enablement per project: safe mode (bundled extensions only) > the per-project override in `~/.muon/projects/<project>/extensions.json` > the global `enabled` flag.

---

## 10. Lifecycle

### On disk

```text
~/.muon/extensions/
  state.json                       what's installed, where it came from, enabled, granted permissions
  <id>@<version>/                  unpacked, treated as read-only
  .staging/<uuid>/                 installs in progress; cleared at startup
  .data/<id>/storage.json          muon.storage; survives updates, removed on uninstall
  .cache/index.json (+ .etag)      the last marketplace index
  .cache/assets/<id>@<version>/    README, CHANGELOG and icon fetched for marketplace detail pages
~/.muon/projects/<project>/extensions.json   per-project overrides (on this machine, not in the repo)
<repo>/.muon/extensions.json                 recommendations only, committed by the team
crates/muon-core/extensions/<id>/            bundled sources, embedded with include_dir!
```

`state.json`:

```json
{
  "version": 1,
  "safeMode": false,
  "installed": {
    "muon-samples.paper-theme": {
      "version": "1.1.0", "enabled": true, "installedAt": 1765000000000,
      "source": { "kind": "marketplace", "url": "http://127.0.0.1:7337/v1", "sha256": "9f2c…" },
      "granted": ["theme"]
    },
    "acme.web-kit": { "version": "1.4.0", "enabled": false, "installedAt": 1765000000000,
      "source": { "kind": "file", "path": "/Users/me/Downloads/acme.web-kit-1.4.0.tgz", "sha256": "…" },
      "granted": ["agents:read", "network:https://api.acme.dev", "mcp:fetch", "shell:install"] }
  },
  "dev": [{ "path": "/Users/me/code/my-extension", "enabled": true }],
  "bundled": { "muon.building": { "enabled": true }, "muon.providers": { "enabled": true } }
}
```

Per-project overrides: `{ "enabled": ["id"], "disabled": ["id"] }`. Recommendations: `{ "recommendations": ["muon-samples.local-models"] }`. When a project with recommendations is opened, the Extensions tab shows a "Recommended for this project" section. Muon never installs anything automatically.

### Install

```mermaid
sequenceDiagram
  participant UI
  participant Engine
  participant Market as Marketplace
  UI->>Engine: extension_plan_install({marketplace: id})
  Engine->>Market: index.json (cached, ETag)
  Engine-->>UI: InstallPlan {id, version, size, permissions, replaces?}
  UI->>UI: consent dialog (skipped if no new permissions)
  UI->>Engine: extension_install(planId)
  Engine->>Market: GET .tgz (progress events)
  Engine->>Engine: sha256 == index, extract to .staging, validate manifest (id and version must match)
  Engine->>Engine: rename to <id>@<version>, update state.json, reload registry
  Engine-->>UI: app event ExtensionsChanged
```

- **Plan, then confirm**: consent is given for exactly the version and permissions in the plan. A plan expires after 10 minutes.
- **Version choice**: the newest version whose `engines.muon` is satisfied. If none is, the install is refused with "Needs Muon ≥ x".
- **Extraction**: only regular files and directories are extracted. No symlinks, hardlinks or devices. No absolute paths or `..`. Limits are 20 MB compressed, 100 MB unpacked and 5,000 entries.
- **Sources**:
  - *From file*: a `.tgz` with no expected hash. The computed sha256 is shown in the consent dialog.
  - *From folder (dev)*: the folder is linked, not copied. It's validated now and watched (below).
- **Uninstall**: refused for bundled extensions. Otherwise it stops MCP clients and frames, removes the folder, the state entry and `.data/<id>`, and deletes the per-project overrides. Settings keys are left in the file and reported as unknown.

### Enable and disable

- Globally and per project, from the detail page ("Disable" or "Disable in this project") and from ⌘K.
- Changing enablement reloads the registry and emits `ExtensionsChanged`. The UI refetches contributions; MCP clients and frames start or stop.
- **Running threads keep their prompt and tools**, so caching holds. New threads get the new set. The detail page says "Applies to new threads."

### Updates

- When `extensions.checkForUpdates` is true (the default), Muon checks at startup and then every 24 hours by refetching the index. Updates are listed in the "Updates (n)" list.
- With `extensions.autoUpdate` true (default false), updates that add **no new permissions** install automatically. Updates that add permissions, or change one (another hook command or matcher, MCP command, host or headers, provider `baseUrl`, external agent URL, §23), always open the consent dialog with what's new and what changed highlighted. Auto-update plans the update from the downloaded package and stops when it finds such a change, leaving it in the Updates list.
- The new version is installed next to the old one, then `state.json` switches to it and the old folder is deleted. On failure, the old version stays active.
- Dev extensions are never updated. Bundled extensions update with the app.

### Errors

- `ExtensionSummary.status` is one of `active`, `disabled`, `error`, `incompatible` or `missing` (a dev folder that has gone).
- `problems` holds load errors and `runtimeProblems` holds runtime ones. Each runtime problem is `{at, contribution, message}`, and the last 20 per extension are kept.
- A problem never crashes the app or blocks startup. A small dot on the Extensions tab and a line in the list row show that an extension has problems.

### Hot reload (dev)

- A `notify` watcher on each dev folder, debounced by 300 ms, re-validates the extension and swaps it in. If the new version is invalid, the extension shows the new problems; the previous good version isn't kept, so authors see errors right away.
- On a swap:
  - The UI gets `ExtensionsChanged`. Frames of that extension reload, keyed by generation.
  - Themes and previews update live.
  - MCP clients restart.
  - New threads get the new prompt and skills.
- "Reload" on the detail page and ⌘K "Extensions: Reload development extensions" force a reload.

### Safe mode

- Turned on with ⌘K "Extensions: Safe mode (disable all)", or by launching with `MUON_SAFE_MODE=1`.
- Only bundled extensions load. A banner on the Extensions tab says safe mode is on.

---

## 11. Marketplace

### Index format (static and cacheable)

`GET {marketplaceUrl}/index.json`, where `marketplaceUrl` defaults to `http://127.0.0.1:7338/v1` (see "Marketplace 1.1 as built" for the server API):

```json
{
  "schemaVersion": 1,
  "name": "muon-mock",
  "displayName": "Muon mock marketplace",
  "generatedAt": "2026-12-05T00:00:00Z",
  "categories": [{ "id": "themes", "displayName": "Themes" }, { "id": "providers", "displayName": "Providers" }],
  "featured": ["muon-samples.local-models", "muon-samples.review-skills"],
  "extensions": [
    {
      "id": "muon-samples.paper-theme",
      "displayName": "Paper",
      "description": "A warm, low-glare light and dark theme.",
      "publisher": { "id": "muon-samples", "displayName": "Muon Samples", "verified": true },
      "categories": ["themes"], "keywords": ["light", "warm"],
      "icon": "extensions/muon-samples.paper-theme/1.1.0/icon.svg",
      "downloads": 1240, "updatedAt": "2026-12-01T12:00:00Z",
      "versions": [
        {
          "version": "1.1.0", "engines": { "muon": ">=0.1.0" }, "publishedAt": "2026-12-01T12:00:00Z",
          "size": 4210, "sha256": "9f2c…",
          "download": "extensions/muon-samples.paper-theme/1.1.0/muon-samples.paper-theme-1.1.0.tgz",
          "readme": "extensions/muon-samples.paper-theme/1.1.0/README.md",
          "changelog": "extensions/muon-samples.paper-theme/1.1.0/CHANGELOG.md",
          "permissions": ["theme"],
          "contributes": { "themes": 1 }
        },
        { "version": "1.0.0", "…": "…" }
      ]
    }
  ]
}
```

- Paths are relative to `marketplaceUrl`. Absolute `https://` URLs are allowed too.
- `permissions` and `contributes` (counts) are computed by the packer, so the list and detail pages render before anything is downloaded.

### Endpoints

All are plain GETs, so the files can be served statically.

| Path | Returns |
|---|---|
| `/v1/index.json` | The whole index, with `ETag` and `Cache-Control: max-age=300`. |
| `/v1/extensions/<id>/<version>/<id>-<version>.tgz` | The archive. |
| `/v1/extensions/<id>/<version>/README.md`, `CHANGELOG.md`, `icon.svg` | Assets for the detail page. |

- **Search** runs in the engine (`marketplace_search`) over the cached index.
  - Scoring: exact id 100, `displayName` prefix 50, a word in `displayName` 30, keyword 20, description 10.
  - Filters: category, installed, and "compatible only" (on by default).
  - Sorts: relevance, downloads, updated, name.
  - Pages of 50.
  - This is fine up to roughly 5,000 entries. Past that, add `GET /v1/search`.
- **Fetching rules** (from bb's `marketplace-http.ts`):
  - https only, except `http://` to loopback hosts;
  - no credentials in URLs;
  - the index is capped at 8 MB and archives at 20 MB;
  - 15 s to the first byte, then a 30 s stall timeout;
  - redirects only to https.

### Mock server: `tools/mock-marketplace/`

Plain Node with **no dependencies** (`node:http`, `node:crypto`, `node:zlib`, `node:fs`).

```text
tools/mock-marketplace/
  README.md
  server.mjs        static server for dist/ on :7337 with ETag; --port, --delay-ms (to see progress), --fail <id> (serve a bad sha)
  build.mjs         packs every source folder into dist/v1/…, writes index.json
  pack.mjs          deterministic tar.gz (sorted entries, mtime 0, uid/gid 0, mode 644/755); also an author CLI:
                    node tools/mock-marketplace/pack.mjs <folder> → <id>-<version>.tgz
  catalog.json      categories, featured, download counts, publishedAt per version
  extensions/<id>@<version>/   sources; two versions of paper-theme exercise updates
```

- `package.json` gets `"mock-marketplace": "node tools/mock-marketplace/build.mjs && node tools/mock-marketplace/server.mjs"`.
- `dist/` is git-ignored.
- `build.mjs` validates each manifest against `docs/schemas/muon-extension.schema.json`. That's a small hand-written validator for the subset we use, so it stays dependency-free.

### Sample extensions

All of these work with the declarative points except #9.

| # | Id | Contributes | Exercises |
|---|---|---|---|
| 1 | `muon-samples.paper-theme` (1.0.0, 1.1.0) | `themes` (light and dark, with editor palettes) | themes, updates |
| 2 | `muon-samples.review-skills` | `skills`: code-review, write-tests, release-notes (one with `widgets/summary.json`) | skills, widget templates |
| 3 | `muon-samples.local-models` | `providers`: Ollama and LM Studio (keyless, `openai-chat`); `settings`: `localModels.ollamaUrl` and `localModels.lmStudioUrl` | providers, settings substitution |
| 4 | `muon-samples.fetch` | `mcpServers.fetch`: `uvx mcp-server-fetch`, `requires: ["uvx"]`, `readOnlyTools: ["fetch"]` | MCP stdio, a missing-binary problem |
| 5 | `muon-samples.git-commands` | `commands`: Pull (ff-only), Prune merged branches (`confirm`), Show log graph; `composerActions`: none | shell commands |
| 6 | `muon-samples.prompt-macros` | `commands` with `prompt`: Review this branch, Explain this diff, Write release notes; `composerActions`: Review | prompt commands, composer actions |
| 7 | `muon-samples.plain-writing` | `writingStyles`: Plain, Terse; `instructions`: "Docs tone" gated on `plainWriting.docsTone` | writing styles, conditional instructions |
| 8 | `muon-samples.stack-presets` | `permissionPresets`: Node (pnpm and npm), Rust (cargo), Python (uv and pytest), each with `detect` | presets |
| 9 | `muon-samples.token-meter` | `panels.meter` (scope project), `main` with `statusItems`, `permissions: ["agents:read"]` | tier 3, shipped after WP-E |
| 10 | `muon-samples.extra-previews` | `previews`: `.mdc` as markdown, `.jsonl` as code/json, `.d2` as code | preview mappings |

### Settings

| Key | Type | Default |
|---|---|---|
| `extensions.marketplaceUrl` | string | `http://127.0.0.1:7337/v1` |
| `extensions.checkForUpdates` | boolean | `true` |
| `extensions.autoUpdate` | boolean | `false` |

---

## 12. UI

### Extensions view

- A **top tab** like Settings, with kind `extensions` and id `extensions`, global rather than per project. It's opened with ⌘⇧X, from ⌘K, or from a puzzle icon next to the Settings gear in the title bar.
- Two columns, black and white, using the same type scale as Settings.

```text
┌──────────────────────────────┬────────────────────────────────────────────────────────────┐
│ [Search extensions…        ] │ ◻ Local models                    [Install] or [Disable ▾]  │
│ Installed · Marketplace · Updates 2      │ muon-samples.local-models · 1.2.0 · Muon Samples │
│ Category: All ▾              │ Ollama and LM Studio as model providers.                   │
│ ─ Recommended for this project│ Overview · Contributions · Permissions · Changelog         │
│ ◻ Paper            1.1.0  ●  │ ────────────────────────────────────────────────────────── │
│   Warm low-glare theme       │ (README rendered with the chat Markdown component)         │
│ ◻ Web kit          1.4.0  !  │                                                            │
│   1 problem                  │                                                            │
└──────────────────────────────┴────────────────────────────────────────────────────────────┘
```

- **List rows**:
  - a 20 px icon in grayscale;
  - the name and version;
  - one line of text: the description, or the problem count;
  - a state glyph on the right: `●` enabled, `○` disabled, `!` problems, `↑` update available.
- **Lists**:
  - **Installed** puts bundled extensions last, labeled "Built in".
  - **Marketplace** shows search results, with featured extensions when the query is empty.
  - **Updates** has an "Update all" action.
- **Detail page**:
  - The header has the icon, name, id, version and publisher.
  - The main button is one of Install, Uninstall (hidden for bundled extensions) or Update.
  - A split button offers Enable or Disable, globally or for this project.
  - There's a version menu ("Install another version…").
  - Tabs:
    - **Overview**: the README, rendered by `features/chat/items/Markdown`. Links open externally and images are allowed only from the extension.
    - **Contributions**: grouped lists that show exactly what changes. That means skill names and descriptions, instruction text (collapsed), provider names and models, MCP command lines, shell command lines, settings (with a link to Settings filtered to them), theme swatches, file types and panels.
    - **Permissions**: one plain sentence each.
    - **Changelog**.
    - **Problems**, shown only when there are any.
- **Install progress**: the main button becomes a thin progress bar with a label ("Downloading 42%", "Verifying", "Installing"), driven by `ExtensionInstallProgress`. When it finishes, a toast says "Installed Paper" and offers an action such as "Select theme", "Apply preset…" or "Show panel", depending on what the extension contributes.
- **Consent dialog**: titled "Install Web kit?", with the permission sentences and the full command lines. The buttons are Install and Cancel. An update that adds permissions marks the new ones.
- **Dev extensions**: they get a "Development" label, the folder path, a Reload button and the last reload time.

### ⌘K entries

- "Extensions: Show installed" (⌘⇧X)
- "Extensions: Search marketplace…" (opens the tab and focuses search)
- "Extensions: Install from folder…"
- "Extensions: Install from file…"
- "Extensions: Check for updates"
- "Extensions: Reload development extensions"
- "Extensions: Safe mode (disable all)" or "Extensions: Leave safe mode"
- From contributions: "<Category>: <Command title>", "Show <panel title>" and "Color theme: <title>".

### Settings page

- Extension settings appear under an **Extensions** group in `CategoryNav`, with one category per extension.
- The Providers section marks extension providers with "from Local models", linking to the extension.

---

## 13. Built-ins that become internal extensions

Bundled extensions live in `crates/muon-core/extensions/<id>/`, are embedded with `include_dir!`, and have ids under `muon.`. They can be disabled but not uninstalled. They're listed with "Built in" and update with the app.

| Built-in today | Verdict | Cost | What it buys |
|---|---|---|---|
| `web-ui` skill (`WEB_UI_DEFAULT` in `preferences.rs`, `skills::with_web_ui_defaults`) and the writing style (`WRITING_STYLE_DEFAULT`) | **Move** to `muon.building`: `skills/web-ui/SKILL.md` and `writingStyles: [plain]` | Settings `building.useDefaults` and `building.webUi` go away, and `building.writingStyle` changes from text to an enum. That needs a migration (below). | About 25 lines of Rust and two large constants leave core. It proves the skills and writing-style points. "Building defaults off" becomes "disable the extension", and writing styles become a marketplace category. |
| Built-in provider definitions (`crates/muon-core/providers/*.json` from the rewrite) except Anthropic | **Move** to `muon.providers` | Little. The provider loader gets an extra root per extension. | One way to load providers, and users can turn off provider families they don't use. Anthropic stays in core because onboarding and the default model depend on it. |
| Mermaid (rendered inline in chat Markdown and in `.mmd` previews, with prompt guidance in `prompt.rs`) | **Stay core** | Moving it would mean rendering in iframes, losing the inline transcript diagrams and pan-zoom integration, and splitting the prompt guidance from the renderer. | Nothing worth that cost. |
| Screenshot tool (`tools/screenshot.rs`) and visual-progress guidance | **Stay core** for now | As an MCP server it would need its own binary or process, lose `image_for_model` directness, and be packaged per OS. | Revisit as the first "bundled MCP server" once MCP has proved itself. |
| Default theme (the `index.css` tokens and the `muon-light`/`muon-dark` Monaco themes) | **Stay core** as the `muon` fallback | n/a | Themes inherit from it, so it must always exist. |
| Widgets (`show_widget`) | **Stay core** | n/a | It's an engine tool with a protocol and a validator, and it's central to the agents-first UI. |
| Read-only command list and permission rules (`permissions.rs`) | **Stay core** | n/a | This is security policy. Extensions only *suggest* rules (presets). |
| (new) Extension authoring skill | **Add** `muon.extension-dev`, disabled by default | Writing and maintaining the skill text. | An agent can scaffold, validate (`pack.mjs`) and hot-reload an extension, then point the user to "Install from folder". bb's `plugin-api-docs` and authoring skill are the model. |

### Migration (runs once, at the first start with extensions)

1. If `building.useDefaults` is explicitly `false`, disable `muon.building`. Then remove the key.
2. If `building.webUi` is explicitly set, write it to `~/.muon/skills/web-ui/SKILL.md`, which is a new personal root that shadows the bundled skill. Then remove the key.
3. If `building.writingStyle` is explicitly set to text that differs from the default, append it to `instructions.custom` under a `Writing style:` heading. Then set the key to `muon.building/plain`.
4. Show one toast: "Building defaults are now the Building extension. Your edits were kept."

---

## 14. Engine, shell and protocol changes

### Rust layout (muon-core)

```text
src/extensions/
  mod.rs          Registry (pub(crate)), ExtensionId, EffectiveSet, re-exports
  manifest.rs     serde types, validate() -> Result<Manifest, Vec<Problem>>, semver check
  registry.rs     discovery (bundled, installed, dev), enablement, merge, problems, generation counter
  state.rs        state.json and per-project overrides, atomic writes
  install.rs      plan, download hook, sha256, safe tar extract, rename, uninstall
  marketplace.rs  index fetch and cache, search, asset fetch
  bundled.rs      include_dir!("$CARGO_MANIFEST_DIR/extensions")
  fs.rs           ExtensionFs: Disk(PathBuf) | Embedded(&'static Dir)
  watch.rs        notify watcher for dev folders
  subst.rs        ${setting:} ${env:} ${extensionPath} substitution (data only; shell commands get env vars)
src/mcp/
  mod.rs          McpManager: clients keyed by (project, server), lifecycle, tool cache
  tool.rs         McpTool implements Tool
src/engine/extensions.rs   Engine methods (below)
src/engine/commands.rs     run_extension_command (shell)
extensions/muon.building/, extensions/muon.providers/, extensions/muon.extension-dev/
```

New dependencies:
- `semver`, `sha2`, `flate2`, `tar` and `include_dir` in muon-core;
- `notify` for dev hot reload;
- `rmcp` with the client, child-process and streamable-HTTP client transports. We take the official SDK rather than hand-rolling one, because MCP protocol revisions move fast.

### Touch points in existing code

- `skills.rs`: `discover(project, extra: &[ExtensionSkillRoot])`, the `~/.muon/skills` root, and the renaming of lower-precedence extension skills to `<ext>:<skill>`. `with_web_ui_defaults` is deleted.
- `prompt.rs`: `PromptInputs` gains `extension_instructions: &[(String /*id*/, String)]`, and `writing_style` comes from the chosen style.
- `preferences.rs`: `declarations()` becomes `declarations(extensions: &[ExtensionSetting])`, and so do `load`, `with_setting` and `specs`. It adds `extensions.*` and `appearance.colorTheme`, and removes `building.useDefaults` and `building.webUi`.
- `tools/mod.rs`: `Tool::name` and `Tool::description` return `&str` instead of `&'static str`, because MCP tools have runtime names. `ToolSet::standard(skills, extra: Vec<Arc<dyn Tool>>)`.
- `permissions.rs`: `ProjectRules.tools: Vec<String>`. `evaluate(..., tool_name)` allows Execute calls to tools listed there, and `remember` learns them.
- `engine/mod.rs`: `prompt_for` and `start_thread`, `spawn_subagent` and `revive_subagent` ask the registry for the effective set for the project. `Engine::open` builds the `Registry`, runs the migration and starts the watcher.
- `store.rs`: `extensions_dir()` and `project_extensions_path(project)`.
- `EventSink` gains `fn emit_app(&self, event: &AppEvent) {}`, with a default no-op so tests keep compiling. `src-tauri/src/lib.rs` forwards it on the new channel `muon://app`. If the providers rewrite has added an app-level event channel by then, reuse it.

### Protocol (Rust `protocol.rs`, generated into `src/lib/protocol.generated.ts`)

```ts
type ExtensionSource = { kind: "bundled" } | { kind: "marketplace"; url: string; sha256: string }
  | { kind: "file"; path: string; sha256: string } | { kind: "dev"; path: string };
interface ExtensionSummary {
  id: string; version: string; displayName: string; description: string; icon: string | null; // muon-ext:// URL or "lucide:x"
  categories: string[]; source: ExtensionSource;
  status: "active" | "disabled" | "error" | "incompatible" | "missing";
  enabledGlobally: boolean; projectOverride: "enabled" | "disabled" | null;
  problems: string[]; runtimeProblems: { at: number; contribution: string; message: string }[];
  update: { version: string; newPermissions: string[] } | null;
}
interface ExtensionDetail extends ExtensionSummary {
  readme: string | null; changelog: string | null; permissions: PermissionLine[];
  contributions: ContributionSummary;        // what the Contributions tab lists
}
interface PermissionLine { id: string; text: string; detail?: string }   // detail holds command lines and hosts
interface UiContributions {                  // the effective set for a project, consumed by the UI
  generation: number;
  themes: { id: string; title: string; light?: ThemeVariant; dark?: ThemeVariant }[];
  commands: { id: string; title: string; category: string; icon?: string; kind: "shell" | "prompt" | "panel" | "code";
              prompt?: string; send?: boolean; panel?: string }[];
  composerActions: { command: string; icon?: string }[];
  statusItems: { extensionId: string; id: string; tooltip: string; command?: string }[];
  previews: { extensionId: string; id?: string; title?: string; extensions: string[]; as?: string; language?: string;
              entry?: string; priority?: "default" | "option" }[];
  panels: { extensionId: string; id: string; title: string; icon?: string; entry: string; scope: "global" | "project" | "thread" }[];
  mains: { extensionId: string; entry: string; activation: "lazy" | "startup" }[];
  granted: Record<string, string[]>;         // extensionId -> permissions, for the bridge
}
interface InstallPlan { planId: string; id: string; version: string; size: number; permissions: PermissionLine[];
                        newPermissions: string[]; replaces: string | null }
interface MarketplaceEntry { id: string; displayName: string; description: string; publisher: { id: string; displayName: string; verified: boolean };
  categories: string[]; iconUrl: string | null; downloads: number; updatedAt: string; latest: string; compatible: boolean;
  installed: string | null; permissions: string[]; contributes: Record<string, number> }
type AppEvent =
  | { type: "extensionsChanged"; generation: number }
  | { type: "extensionInstallProgress"; planId: string; phase: "downloading" | "verifying" | "installing" | "done" | "failed";
      received: number; total: number; error?: string }
  | { type: "extensionProblem"; id: string; message: string };
```

### Tauri commands (in `src-tauri/src/commands.rs`, each a thin call into `Engine`)

`extensions`, `extension_detail(id)`, `extension_contributions(project_id?)`, `extension_set_enabled(id, enabled, project_id?)`, `extension_plan_install(source)`, `extension_install(plan_id)`, `extension_uninstall(id)`, `extension_add_dev(path)`, `extension_reload(id?)`, `extension_check_updates`, `extension_set_safe_mode(on)`, `extension_apply_preset(id, preset_id, project_id)`, `extension_run_command(id, command_id, agent_id?, project_id?)`, `extension_storage(id, op)`, `extension_fetch(id, request)`, `marketplace_search(query)`, `marketplace_detail(id)`.

There's also an internal `Engine::extension_asset(id, path)` for the scheme handler.

---

## 15. Implementation plan

### Preconditions

Start after these in-flight changes land:

| In-flight work | Where this plan touches it |
|---|---|
| Providers rewrite | Provider loading must take extra roots (WP-A). `ProviderSummary` gets `extensionId` (Phase 0). `ProviderRow.tsx` shows "from extension" (WP-D). The definitions move into `muon.providers` (WP-F). The samples must follow the final provider file format (WP-C). |
| Drag-and-drop attachments | It edits `features/chat/Composer.tsx`, `ThreadComposer.tsx` and probably `OptionsBar.tsx`. WP-D adds only one `<ExtensionComposerActions />` mount in `OptionsBar.tsx`. |
| Per-agent task lists | It probably adds an engine tool, runner dispatch, prompt guidance and a panel. WP-A (`prompt.rs`), WP-B (`tools/mod.rs`, `runner.rs`) and WP-D/E (`panels.ts`) touch the same files, so rebase on it. |
| Tab pinning | `tabs-store.ts`, `TopTabs.tsx`, `top-tab-menu.ts` and `pinned-tabs.ts`. WP-D adds the `extensions` tab kind next to `settings`. |

### Phase 0: contract (one agent, done before the fan-out)

- **Owns**:
  - `crates/muon-protocol/src/protocol.rs`: the extension types above;
  - `src/lib/protocol.generated.ts`: regenerated with `pnpm gen:protocol`;
  - `src/lib/api.ts`: wrappers and `onAppEvent`;
  - `src-tauri/src/commands.rs`: every command stubbed to call an `Engine` method that returns `Err("not implemented")`;
  - the `EventSink::emit_app` default method and the `muon://app` forwarding in `src-tauri/src/lib.rs`;
  - `docs/schemas/muon-extension.schema.json`;
  - empty modules `extensions/mod.rs` and `mcp/mod.rs` with the trait and function signatures the work packages build on: `Registry::effective(project) -> EffectiveSet`, `EffectiveSet::{skills_roots, instructions, writing_style, settings, providers, mcp_servers, ui}` and `install::install_archive(bytes, expected: Expected) -> Result<InstallReport>`;
  - the new crate dependencies in `Cargo.toml`.
- **Test**: `cargo test` and `pnpm test` are green, and `tsc` passes.

### Phase 1: in parallel, 4 agents

**WP-A: engine extension core.** Owns:
- `crates/muon-core/src/extensions/{mod,manifest,registry,state,install,bundled,fs,watch,subst}.rs`
- `src/engine/extensions.rs`
- `crates/muon-core/extensions/muon.building/`
- edits to `skills.rs`, `prompt.rs`, `preferences.rs`, `engine/settings.rs`, `store.rs`, and `engine/mod.rs` (`prompt_for` and `Engine::open` only)
- the provider-root hookup in `provider/` (coordinated with the providers rewrite)
- the migration in §13

Tests:
- table tests for manifest validation: every rule in §4 and §6 gets a failing case;
- extraction rejects `..`, absolute paths, symlinks, hardlinks and over-limit archives;
- a sha mismatch leaves no trace;
- precedence (skills renaming, providers, settings namespace);
- enable and disable, globally and per project, and safe mode;
- the migration's three cases;
- the watcher reloads after a file change (with a tempdir);
- an e2e test in the style of `engine/e2e.rs`: dev-install `tools/mock-marketplace/extensions/muon-samples.plain-writing@1.0.0` and `review-skills`, start a thread with the scripted provider, and assert the system prompt contains the instructions block and the skill lines, sorted.

**WP-B: MCP, shell commands and presets.** Owns:
- `crates/muon-harness/src/mcp/**`
- `src/engine/commands.rs`
- edits to `tools/mod.rs` (the `Tool` name change and `ToolSet::standard(skills, extra)`), `permissions.rs` (tool rules), `engine/runner.rs` (only if dispatch needs it), and `engine/mod.rs` (only the `ToolSet::standard` call sites)
- `extension_apply_preset` and `extension_run_command`

Tests:
- an MCP round trip against an in-process `rmcp` server over a duplex transport (list, call, error, image content);
- restart and backoff after a crash, using a stub child that exits;
- `requires` detects a missing binary;
- the tool name sanitizer;
- in Ask mode, `readOnlyTools` doesn't ask, other tools do, and "Always allow" persists `tools`;
- preset patterns are validated and merged as a union;
- shell commands run in the right cwd, with the env vars set, a timeout and captured output.

**WP-C: marketplace.** Owns:
- `crates/muon-core/src/extensions/marketplace.rs` (plus install-plan glue that calls WP-A's `install_archive`)
- `tools/mock-marketplace/**`, including all 11 sample sources
- the `mock-marketplace` script line in `package.json`

Tests:
- `node --test tools/mock-marketplace/*.test.mjs`: packing is deterministic (same sha twice), the index shape is right, and `build` fails on an invalid manifest;
- Rust: search scoring and filters over a fixture index; ETag cache; refusal of plain http to a non-loopback host, of credentials in URLs and of oversized bodies;
- version choice by `engines.muon`;
- an e2e test with the mock server spawned when `node` is present (skipped otherwise): plan, install `paper-theme` 1.0.0, check for updates, and see that 1.1.0 is offered.

**WP-D: Extensions UI and declarative UI contributions.** Owns:
- `src/features/extensions/**`, except `host/`
- `src/features/workspace/tabs-store.ts` (the `extensions` kind), `TopTabs.tsx` and `TitleBar.tsx` (entry icon)
- `src/features/palette/CommandPalette.tsx` (the extension group)
- `src/app/use-shortcuts.ts` (⌘⇧X)
- `src/features/preferences/CategoryNav.tsx` and `PreferencesPage.tsx` (Extensions group)
- `src/features/providers/ProviderRow.tsx` ("from extension")
- `src/features/chat/OptionsBar.tsx` (one mount)
- theme application: `src/features/extensions/contributions/themes.ts`, plus a refactor of `features/inspector/monaco/themes.ts` to export `buildTheme(palette)` and the base palettes, and `use-monaco-theme.ts`
- preview mapping: `features/preview/kind.ts` takes extra mappings

The UI works against Phase 0 stubs plus a fixture `UiContributions` until WP-A and WP-C land.

Tests (vitest):
- pure `model.ts`: list filtering and sorting, permission sentences, state glyphs;
- theme token merge and the CSS-injection guard;
- preview resolution order;
- command palette grouping;
- `tabs-store` with the extensions tab;
- an RTL test that the consent dialog lists new permissions on update;
- manual check against the mock server: install, progress, enable and disable, dev reload, safe mode.

### Phase 2: after A, C and D land

**WP-E: code UI tier (one agent).** Owns:
- `src-tauri/src/extension_scheme.rs` and `src-tauri/extension-sdk/{muon.js,muon.d.ts,muon.css}`
- `src/features/extensions/host/**` (`ExtensionFrame.tsx`, `bridge.ts`, `background.ts`)
- `src/features/workspace/panels.ts` and `panels/registry.ts` (the `extension` kind) and `panels/ExtensionPanel.tsx`
- `features/preview/FilePreview.tsx` ("Open with" and code previews)
- the title-bar status items
- sample #9 (`token-meter`)

Tests:
- vitest for `bridge.ts`: it rejects messages from the wrong source, checks each permission row in §8, applies rate limits and caps message size;
- Rust for asset serving: containment, MIME types and the CSP header;
- a manual security check, which is a release blocker: a hostile test extension tries `window.parent`, `__TAURI_INTERNALS__`, `fetch("ipc://…")`, `fetch("https://example.com")`, top navigation and popups, and every one must fail;
- `token-meter` shows live cost.

**WP-F: bundled migration and the authoring skill (the WP-A agent, after the providers rewrite).**
- Move the provider definitions into `muon.providers`, keeping Anthropic in core.
- Write the `muon.extension-dev` skill.
- Update `README.md` (Layout section) and add `docs/extensions.md`, an author guide generated from this design.

Tests:
- the providers list is unchanged, apart from labels, with `muon.providers` enabled;
- disabling it removes those providers but keeps Anthropic.

### Dependency graph

```mermaid
flowchart LR
  P0[Phase 0 contract] --> A[WP-A engine core]
  P0 --> B[WP-B MCP + commands]
  P0 --> C[WP-C marketplace + mock]
  P0 --> D[WP-D Extensions UI]
  A --> E[WP-E code UI tier]
  C --> E
  D --> E
  A --> F[WP-F bundled providers + docs]
```

---

## 16. Open questions for the user

1. **Should the code tier ship in v1?** The recommendation is to ship the declarative extensions first (Phase 1) and add iframes in Phase 2, once the security check passes.
2. **Is the writing style change acceptable?** `building.writingStyle` changes from free text to a picker of styles, and edited text moves into Custom instructions. The alternative is to keep a free-text override in the `muon.building` extension's settings.
3. **Where will the real marketplace be hosted?** The static index allows GitHub Pages plus a release-artifacts repo (bb uses `get-bb/marketplace`). The questions are who reviews submissions and whether there's a "verified publisher" flag.
4. **Signing**: should packages and the index be signed (minisign or sigstore, as Open VSX now does) before a public marketplace, or is sha256 from an https index enough?
5. **Secrets** for MCP servers and extension settings, such as a GitHub token: is `${env:…}` enough for now, or should we add a keychain-backed `secret` setting type?
6. **Claude Code plugin compatibility**: should "Install from folder" also accept a `.claude-plugin/plugin.json` folder, mapping `skills/` to skills, `commands/*.md` to prompt commands and `.mcp.json` to MCP servers? It's cheap and fits Muon's Claude Code compatibility.
7. **Project `.mcp.json`**: should Muon read it outside extensions (after a one-time trust prompt per project), as Claude Code does?
8. **Agents suggesting extensions**: should an agent be able to show a widget that proposes "Install Local models" (the user still clicks), or should installs stay out of reach of agents?

### Answers (2026-12-04)

1. **Code tier: in v1.** The iframe tier is built in Phase 1, in parallel with the declarative tier. The hostile-extension security check still has to pass before it's enabled by default.
2. **Writing style:** a picker, with existing edited text migrated into Custom instructions.
3. **Hosting:** for now, the mock marketplace only. The real host and review process will be decided before going public.
4. **Signing:** sha256 from an https index for now, with signing planned before a public marketplace.
5. **Secrets:** `${env:…}` for now. The keychain-backed `secret` setting type comes later. Amended 2026-12-05: MCP servers added in Muon reference values saved in `config.json` as `${secret:NAME}`, each bound to its own server (see "Adding MCP servers" in §6).
6. **Claude Code plugin folders:** accepted by "Install from folder" and converted on install.
7. **Project `.mcp.json`:** read, with a one-time approval per server before it starts. Amended 2026-12-05: Muon also writes it when the user (or an agent they confirm) adds a project server, and that write counts as the approval (see "Adding MCP servers" in §6).
8. **Agents suggesting extensions:** allowed through a widget. The user always clicks Install, and agents can never install.

## 17. Amendment: open marketplace protocol, multiple sources (2026-12-04)

The user wants the marketplace to be open. The protocol is a published standard, anyone can host a marketplace, and Muon ships with one default source. This supersedes the single `extensions.marketplaceUrl` in sections 11 and 14.

### The spec is a deliverable
- **The protocol document:** `docs/marketplace-protocol.md` is a standalone, versioned spec (`muon-marketplace/1`) written for third-party implementers. It covers:
  - the endpoints (`index.json`, per-extension `versions` and package URLs);
  - the response schemas and the package format (`.tgz` layout, manifest location);
  - sha256 integrity, caching (`ETag`/`Cache-Control`) and error shapes;
  - size limits, version negotiation (`schemaVersion`) and a conformance checklist.
- **Schemas:** JSON Schemas are checked in next to it at `docs/schemas/marketplace-index.schema.json` and `docs/schemas/muon-extension.schema.json`.
- **The static form is enough:** a folder of files on any static host (GitHub Pages, S3, a git repo's raw files) is a valid marketplace. Search runs client-side in the engine over the index, so a source needs no server logic.
- **Reference implementation and tooling:** `tools/mock-marketplace/` is the reference implementation and also ships two tools:
  - `pack` turns an extension folder into a `.tgz` plus its index entry;
  - `validate` checks an index or package against the spec.
  
  Anyone can build their own marketplace with them.

### Multiple sources
- **Setting:** `extensions.marketplaces` is a list of `{ "id", "name", "url", "enabled" }`. The default list has one entry, the default Muon marketplace, which points at the mock server for now. Users can add, disable or remove sources in the Extensions UI ("Manage sources…") or in settings.json.
- **Adding a source:** Muon fetches and validates the source's index first, then shows a one-time trust prompt with the source's name, URL and extension count. Only https sources are allowed, except localhost for development.
- **Browsing:** the Marketplace list merges every enabled source. Each entry shows its source when it isn't the default, and a source filter sits next to the categories.
- **Identity across sources:** an extension is identified by `id` plus source. If the same `id` appears in several sources, the user's earlier install source wins for updates; Muon never switches an installed extension to another source silently. The detail page lets the user pick which source to install from.
- **Installed metadata:** each installed extension records its `source` (id and url) for update checks. Updates are checked against that source only.
- **Engine and API:** `extensions_marketplaces()`, `add_marketplace(url)` (which validates and returns the summary for the trust prompt), `remove_marketplace(id)` and `set_marketplace_enabled(id, enabled)`. Search and detail calls take an optional `source` filter.

### Work packages
- **WP-C** also owns the protocol doc, the schemas, `pack`, `validate`, the multi-source client and the merge.
- **WP-D** owns "Manage sources" and the source filter and labels.

## 18. Phase 0 contract as built (2026-12-05)

Read this first. It records exactly what Phase 0 added, folding in §17 (multiple marketplaces), §19 (hooks, more API power, consent) and §20 (demos). Where it differs from §§4–15, this section wins. Every engine call below exists and returns the error `Not implemented yet: <what>`; the app runs unchanged and no UI uses any of it yet.

### Files

| Path | What | Builds it |
|---|---|---|
| `crates/muon-protocol/src/protocol.rs` | Every wire type below (sections "Extensions", "Marketplaces", "Hooks"), new `EngineEvent` variants, `AgentEvent::HookRan`, `ProviderSummary.extension_id`, `SettingSpec.extension_id` | shared; additive edits only |
| `src/lib/protocol.generated.ts` | Generated from the above (`pnpm gen:protocol`) | shared |
| `src/lib/api.ts` | One wrapper per command (names below) | shared |
| `src/lib/extension-host-api.ts` | The frame postMessage contract: messages, methods, permissions, limits | WP-E (bridge and SDK) |
| `src-tauri/src/commands.rs` | Every command, registered, in the "Extensions" section at the end | shared |
| `crates/muon-extensions/src/lib.rs` | `EffectiveSet`, permission constants, `asset_url`, `ExtensionAsset`, `not_implemented`; the `Registry` is in `crates/muon-core/src/extensions/registry.rs` | WP-A |
| `crates/muon-extensions/src/install.rs` | `install_archive`, `install_folder` | WP-A |
| `crates/muon-harness/src/mcp/mod.rs` | `McpManager`, `ServerSpec` | WP-B |
| `crates/muon-harness/src/hooks/mod.rs` | `Hooks`, `HookSpec`, `HookVerdict` | WP-H |
| `crates/muon-core/src/engine/extensions.rs` | Engine methods: list, detail, contributions, enablement, dev, safe mode, assets | WP-A |
| `crates/muon-core/src/engine/marketplace.rs` | Engine methods: sources, search, detail, plan, install, updates | WP-C |
| `crates/muon-core/src/engine/commands/` | Engine methods: shell and prompt commands, presets | WP-B |
| `crates/muon-core/src/engine/extension_host.rs` | Engine methods behind the host API: storage, fetch, shell, file writes | WP-E |
| `crates/muon-core/src/engine/code_hooks.rs` | Engine methods: code hook registration and results | WP-H |
| `docs/schemas/muon-extension.schema.json` | Manifest schema (§4, §6, §19 `contributes.hooks`) | WP-C keeps it in sync |
| `docs/schemas/marketplace-index.schema.json` | Index schema, `muon-marketplace/1` | WP-C |

The skeleton modules carry `#![expect(dead_code, reason = …)]`. Delete the attribute once the module is wired in; the compiler warns when it's no longer needed.

### Rust skeletons

```rust
// extensions/mod.rs
pub const CODE_PERMISSIONS: &[&str];          // agents:read … clipboard:write (list below)
pub const NETWORK_PERMISSION_PREFIX: &str;    // "network:"
pub const HOOKS_PERMISSION_PREFIX: &str;      // "hooks:"
pub fn asset_url(id: &str, version: &str, path: &str) -> String;   // muon-ext://localhost/<id>/<version>/<path>; http://muon-ext.localhost/… on Windows
pub struct ExtensionAsset { pub bytes: Vec<u8>, pub mime: &'static str }   // re-exported as muon_core::ExtensionAsset
pub struct Registry;      // Default; generation() -> u64
impl Registry { pub fn effective(&self, project: Option<&ProjectId>) -> Arc<EffectiveSet> }
pub struct EffectiveSet;  // Default = empty
impl EffectiveSet {
    pub fn skills_roots(&self) -> &[ExtensionSkillRoot];          // { extension_id, extension_name, dir }
    pub fn instructions(&self, role: Role) -> impl Iterator<Item = &ExtensionInstruction>;  // { extension_id, id, roles, text }; none for Role::Context
    pub fn writing_style(&self) -> Option<&str>;
    pub fn settings(&self) -> &[SettingSpec];                      // extension_id and category set
    pub fn providers(&self) -> &[ExtensionProvider];               // { extension_id, path, json } with variables substituted
    pub fn mcp_servers(&self) -> &[mcp::ServerSpec];
    pub fn mcp_server_unless(&self, name: &str) -> Option<&str>;    // the provider tool that makes a server unneeded
    pub fn provider_tools(&self) -> &[ExtensionProviderTool];      // { extension_id, request: ServerToolRequest }, options read from settings
    pub fn hooks(&self) -> &[hooks::HookSpec];                     // command hooks, install order
    pub fn ui(&self) -> &UiContributions;
    pub fn external_agents(&self) -> &[ExternalAgentSpec];         // contributes.externalAgents, see external-agents.md §5
}

// extensions/install.rs
pub struct Expected { id: Option<String>, version: Option<String>, sha256: Option<String>, manifest: Option<serde_json::Value> }
pub struct InstallReport { id: String, version: String, dir: PathBuf, sha256: String }
pub fn install_archive(extensions_dir: &Path, bytes: &[u8], expected: &Expected) -> Result<InstallReport>;
pub fn install_folder(extensions_dir: &Path, folder: &Path, expected: &Expected) -> Result<InstallReport>;  // also converts Claude Code plugins

// mcp/mod.rs
pub const DEFAULT_TIMEOUT: Duration;  // 120 s
pub const MAX_TIMEOUT: Duration;      // 600 s
pub struct ServerSpec { name, origin: ServerOrigin, transport: ServerTransport, read_only_tools: Vec<String>, timeout: Duration }
pub enum ServerOrigin { Extension(String), ProjectFile }
pub enum ServerTransport { Stdio { command, args, env, requires }, Http { url, headers } }
pub struct McpManager;  // McpManager::new(events: UnboundedSender<ServerEvent>) (WP-B; it was Default)
impl McpManager {
    pub async fn tools(&self, project: &Path, servers: &[ServerSpec]) -> Vec<Arc<dyn Tool>>;
    pub fn states(&self, project: &Path) -> HashMap<String, ServerState>;   // WP-B
    pub fn set_servers(&self, project: &Path, servers: &[ServerSpec]);      // WP-B; replaces stop_project
    pub fn stop_idle(&self);                                                // WP-B
    pub fn shutdown(&self);                                                 // sync since WP-B
}

// hooks/mod.rs
pub const DEFAULT_TIMEOUT: Duration;  // 60 s
pub const MAX_TIMEOUT: Duration;      // 600 s
pub const BLOCK_EXIT_CODE: i32;       // 2
pub struct HookSpec { event: HookEvent, matcher: Option<String>, origin: HookOrigin, action: HookAction, extension_dir: Option<PathBuf>, timeout: Duration }
pub enum HookOrigin { Extension(String), ProjectFile }
pub enum HookAction { Command { command: String }, Code { registration_id: String } }
pub struct HookContext { thread: AgentId, agent: AgentId, project: ProjectId, cwd: PathBuf, cancel: CancellationToken }  // the turn's token: stopping it kills the running hook and skips the rest
pub struct HookVerdict { decision: Option<HookDecision>, reason: Option<String>, decided_by: Option<String>, additional_context: Vec<String>, updated_input: Option<Value>, updated_prompt: Option<String> }  // Default = proceed
pub trait HookHost { fn report(..); async fn call_code(..) -> Result<HookOutput, String>; fn problem(..) }  // the engine's side
pub struct Hooks;  // Default; Hooks::new(specs in run order, Arc<dyn HookHost>); has(event)
impl Hooks {
    pub async fn session_start(&self, ctx: &HookContext, source: SessionSource) -> HookVerdict;
    pub async fn prompt_submit(&self, ctx: &HookContext, prompt: &str, attachments: &[Attachment]) -> HookVerdict;
    pub async fn pre_tool(&self, ctx: &HookContext, tool: &str, input: &Value) -> HookVerdict;
    pub async fn permission_request(&self, ctx: &HookContext, request: &PermissionRequest, input: &Value) -> HookVerdict;
    pub async fn post_tool(&self, ctx: &HookContext, tool: &str, input: &Value, response: &HookToolResponse) -> HookVerdict;
    pub async fn stop(&self, ctx: &HookContext, last_reply: &str, stop_hook_active: bool) -> HookVerdict;   // SubagentStop when ctx.agent != ctx.thread
    pub async fn notification(&self, ctx: &HookContext, kind: NotificationKind, message: &str);
}
```

Nothing holds a `Registry`, `McpManager` or `Hooks` yet. WP-A adds the registry to `engine::Inner` in `Engine::open`; WP-B adds the `McpManager`. WP-H builds `Hooks` for an agent at each step instead of capturing them per thread (see "WP-H as built").

### Commands

Each Tauri command calls the `Engine` method of the same name (except `extensions_marketplaces`, which calls `Engine::marketplaces`). JS argument names are the camelCase of the Rust ones.

| Command (`api.ts` wrapper) | Arguments | Returns | Owner |
|---|---|---|---|
| `extensions` (`extensions`) | `project_id?` | `ExtensionList` | A |
| `extension_detail` (`extensionDetail`) | `id, project_id?` | `ExtensionDetail` | A |
| `extension_contributions` (`extensionContributions`) | `project_id?` | `UiContributions` | A |
| `extension_set_enabled` (`extensionSetEnabled`) | `id, enabled, project_id?` | `()` | A |
| `extension_uninstall` (`extensionUninstall`) | `id` | `()` | A |
| `extension_add_dev` (`extensionAddDev`) | `path` | `ExtensionSummary` | A |
| `extension_reload` (`extensionReload`) | `id?` | `()` | A |
| `extension_set_safe_mode` (`extensionSetSafeMode`) | `on` | `()` | A |
| `extension_plan_install` (`extensionPlanInstall`) | `request: InstallRequest` | `InstallPlan` | C |
| `extension_install` (`extensionInstall`) | `plan_id` | `ExtensionSummary` | C |
| `extension_check_updates` (`extensionCheckUpdates`) | | `ExtensionSummary[]` with updates | C |
| `extensions_marketplaces` (`marketplaces`) | | `MarketplaceSourceSummary[]` | C |
| `add_marketplace` (`addMarketplace`) | `url` | `MarketplaceSourceSummary` | C |
| `remove_marketplace` (`removeMarketplace`) | `id` | `()` | C |
| `set_marketplace_enabled` (`setMarketplaceEnabled`) | `id, enabled` | `()` | C |
| `marketplace_search` (`marketplaceSearch`) | `query: MarketplaceQuery` | `MarketplaceResults` | C |
| `marketplace_detail` (`marketplaceDetail`) | `id, source?` | `MarketplaceDetail` | C |
| `extension_run_command` (`extensionRunCommand`) | `id, command_id, agent_id?, project_id?` | `ExtensionCommandOutput` | B |
| `extension_run_prompt` (`extensionRunPrompt`) | `id, command_id, agent_id?, project_id?` | `AgentId` (the thread it went to) | B (added) |
| `extension_apply_preset` (`extensionApplyPreset`) | `id, preset_id, project_id` | `()` | B |
| `mcp_servers` (`mcpServers`) | `project_id` | `McpServerStatus[]` | B (added) |
| `set_mcp_server_approval` (`setMcpServerApproval`) | `project_id, name, approved` | `()` | B (added) |
| `add_mcp_server` (`addMcpServer`) | `project_id, add: McpServerAdd` | `()` | added 2026-12-05 |
| `resolve_mcp_server_proposal` (`resolveMcpServerProposal`) | `proposal_id, add: McpServerAdd \| null` | `()` | added 2026-12-05, routed to the thread's runner |
| `claude_code_mcp_servers` (`claudeCodeMcpServers`) | | `mcpServers` of `~/.claude.json` \| null | added 2026-12-05, read-only |
| `extension_storage` (`extensionStorage`) | `id, op: StorageOp` | JSON | E |
| `extension_fetch` (`extensionFetch`) | `id, request: FetchRequest` | `FetchResponse` | E |
| `extension_shell` (`extensionShell`) | `id, agent_id, command` | `ExtensionCommandOutput` | E |
| `extension_write_file` (`extensionWriteFile`) | `id, agent_id, path, text` | `()` | E |
| `extension_set_code_hooks` (`extensionSetCodeHooks`) | `id, hooks: CodeHookRegistration[]` | `()` | H |
| `extension_hook_result` (`extensionHookResult`) | `call_id, output: HookOutput?` | `()` | H |
| `project_hooks` (`projectHooks`) | `project_id` | `ProjectHookFileStatus[]` | H |
| `set_project_hooks_approval` (`setProjectHooksApproval`) | `project_id, file, approved` | `()` | H |

`Engine::extension_asset(id, path) -> Result<ExtensionAsset>` (A) is not a command; WP-E's scheme handler calls it.

### Events

App-level events reuse the existing engine channel: `EngineEvent` on `muon://engine-event`, `onEngineEvent` in `api.ts`. There's no `emit_app` and no `muon://app`.

| `EngineEvent` | Fields | Emitted by |
|---|---|---|
| `extensionsChanged` | `generation` | A, whenever the registry is replaced |
| `extensionInstallProgress` | `planId, phase: InstallPhase, received, total, error` | C |
| `extensionProblem` | `id, message` | anyone recording a runtime problem |
| `mcpServersChanged` | `projectId` | B, when a project's MCP server starts, stops or fails, or an approval changes (added) |
| `marketplacesChanged` | `sources: MarketplaceSourceSummary[]` | C |
| `extensionHookCall` | `callId, extensionId, registrationId, input: HookInput` | H; the UI runs the frame's handler and answers with `extensionHookResult` |

`AgentEvent::HookRan { extensionId, event, ok, decision, reason, rewrote, addedContext, ms }` is per agent, persisted like other agent events. `src/store/agents.ts` ignores it until WP-H adds the transcript line.

### Protocol types

- **Extensions:** `ExtensionSource` (`bundled | marketplace{sourceId,url,sha256} | file{path,sha256} | folder{path} | dev{path}`), `ExtensionStatus`, `ProjectOverride`, `RuntimeProblem`, `ExtensionUpdate`, `ExtensionSummary`, `ExtensionList`, `ExtensionDetail` (flattens the summary), `CapabilityGroup`, `Capability`, `ContributionSummary`, `SkillContribution`, `InstructionRole`, `InstructionContribution`, `WritingStyleContribution`, `ProviderContribution`, `McpTransport`, `McpServerContribution`, `CommandContribution`, `CommandAction` (`shell | prompt | panel | code`), `CommandCwd`, `ThemeContribution`, `ThemeVariant`, `ComposerAction`, `StatusItem`, `BuiltinPreview`, `PreviewPriority`, `PreviewContribution` (`mapping | code`, tagged `form`), `PanelScope`, `PanelContribution`, `Activation`, `MainContribution`, `PresetContribution`, `PresetSuggestion`, `UiContributions`, `InstallRequest` (`marketplace | file | folder`), `InstallPlan`, `InstallPhase`, `ExtensionCommandOutput`, `StorageOp`, `FetchRequest`, `FetchResponse`.
- **Marketplaces:** `MarketplaceSource {id, name, url, enabled}`, `MarketplaceSourceSummary` (source plus `extensionCount`, `fetchedAt`, `error`), `MarketplaceSort`, `MarketplaceQuery` (every field optional; `compatibleOnly` defaults to true; pages of 50), `MarketplaceResults`, `MarketplacePublisher`, `MarketplaceEntry` (has `source` and `featured`), `MarketplaceVersion`, `MarketplaceDetail` (flattens the entry; adds `versions`, `readme`, `changelog`, `capabilities`, `alsoIn`).
- **Hooks:** `HookEvent` (`SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`, `Stop`, `SubagentStop`, `Notification`; serialized with these exact names), `HookDecision` (`allow | deny | ask | block`), `HookInput`, `HookEventInput` (tagged `hook_event_name`), `SessionSource`, `NotificationKind`, `HookToolResponse`, `HookOutput`, `HookContribution`, `CodeHookRegistration {id, event, matcher}`, `ProjectHookFileStatus {file, hooks, state}`, `ProjectHooksState` (`needsApproval | approved | denied`).
- **Changed:** `ProviderSummary.extensionId: string | null` and `SettingSpec.extensionId: string | null`. Both are `None` until WP-A sets them.
- **Provider tools** (`contributes.providerTools`, added 2026-12-05): `WebSource {url, title?}`, `ToolResult.links: WebSource[]` (omitted when empty) for a search's pages, and `AgentEvent::Cited {sources}` for the pages the text just streamed cites. Searches and page reads reuse `toolStarted`/`toolFinished` with the names `web_search` and `web_fetch`. The engine side is `provider/server_tools.rs` (the mapping), the translators, and `engine/provider_tools.rs` (requests, the "isn't available" note, transcript rows).

Naming rules:
- A bare `source` string is always a `MarketplaceSource` id. `ExtensionSource` is the install origin.
- Qualified ids are `<extId>.<cmd>` for commands and `<extId>/<id>` for themes and writing styles.
- Every `entry` is a full `muon-ext:` URL built with `asset_url`.
- Icons are `lucide:<name>` or a `data:` URL.

### Hook wire format

- **Inputs are Claude Code's, snake_case.** Claude Code hook scripts read them unchanged. The common fields are `session_id` (the thread), `agent_id`, `project_id`, `cwd` and `hook_event_name`; each event then adds its own fields (`tool_name`, `tool_input`, `tool_response`, `prompt`, `stop_hook_active`, …). A test in `hooks/mod.rs` pins this shape.
- **Outputs are Muon's flat camelCase `HookOutput`:** `decision`, `reason`, `additionalContext`, `updatedInput` and `updatedPrompt`. `{}` means proceed.
- **Command hooks:**
  - WP-H also accepts Claude Code's output shape (`decision: "block"/"approve"` and `hookSpecificOutput.{permissionDecision, permissionDecisionReason, updatedInput, additionalContext}`).
  - Exit code 2 blocks, with stderr as the reason.
- **Matchers** follow Claude Code over Muon tool names (`bash`, `read_file`, `edit_file`, `write_file`, `mcp__<server>__<tool>`): none, `""` or `*` match everything; letters, digits, `_` and `|` only (`edit_file|write_file`) match those names exactly; anything else is a regex searched in the name (`mcp__.*`, `^bash$`). When importing a Claude Code `hooks.json` or reading `.claude/settings.json`, its tool names (`Bash`, `Read`, `Edit|Write`, …) are mapped to Muon's.
- **Code hooks, end to end:**
  1. The frame calls `hooks.on`.
  2. The bridge assigns a `registrationId` and calls `extensionSetCodeHooks` with the full list.
  3. The engine emits `extensionHookCall`.
  4. The bridge calls the frame's `hook` method.
  5. The bridge sends the frame's reply to `extensionHookResult`.

### Permission ids and capability groups

Each extension's granted permission ids are stored in `state.json` under `granted`. `InstallPlan.newPermissions` and `ExtensionUpdate.newPermissions` use the same ids, and each `Capability.id` is one of them.

| Id | Declared or implied | Group |
|---|---|---|
| `agents:read` | declared | data |
| `transcripts:read` | declared | data |
| `files:read` | declared | data |
| `network:<origin>`, `network:*` | declared | data |
| `agents:write` | declared | agents |
| `hooks:<Event>`, `hooks:*` | declared, for code hooks | agents |
| `commandHooks:<Event>#…` | implied by `contributes.hooks` (detail lists the matchers); never unlocks code hooks | agents |
| `env:<NAME>` | declared: a variable the manifest reads (§23) | data |
| `files:write` | declared | code |
| `shell` | declared | code |
| `agents:control`, `settings:write` | declared | muon |
| `clipboard:write` | declared | low |
| `threads:organize` | declared: rename, Done, folders, pin (step 1, below) | muon |
| `notifications` | declared: `ui.notify` (step 1, below) | low |
| `mcp:<server>#…` | implied (detail: full command line or URL, headers, `readOnlyTools`) | code |
| `shell:<commandId>#…` | implied by `shell` commands | code |
| `shell:hooks.<Event>#…` | implied by command hooks (detail: the commands) | code |
| `provider:<id>#…` | implied ("Sends your prompts to <host>") | data |
| `providerTool:<name>` | implied by `contributes.providerTools` ("Lets agents search the web through your model provider; …") | data |
| `externalAgent:<id>#…` | implied by `contributes.externalAgents` ("Sends conversations you share to <host>", see `external-agents.md` §5) | data |
| `skills`, `instructions`, `writingStyles` | implied ("Changes what agents are told; agents may act on it") | agents |
| `skills:scripts#…` | implied when a skill folder holds a script, found from the package's files (detail: those skills' folders) ("Includes scripts the agent can run") | code |
| `theme`, `settings`, `previews`, `presets`, `panels`, `layoutProfiles`, `modelProfiles`, `menus`, `threadMarks` | implied | low |

An implied id marked `#…` ends in `#` and the first 12 hex digits of the sha256 of its details, so a changed command, matcher, host or `baseUrl` is a new id (§23). The packer computes `permissions` in the index with the same rules, without the hashes; the index's list is a hint, and Muon decides from the package. WP-A owns the engine's computation (manifest to `Vec<Capability>`) and the sentences. WP-D renders the groups and the trust notice.

### Frame host API (`src/lib/extension-host-api.ts`)

- **Messages:**
  - `CallMessage` goes both ways. The frame calls the host (`HostMethods`), and the host calls the frame (`FrameMethods`: `init`, `command`, `hook`).
  - `ReplyMessage` answers a call.
  - `EventMessage` goes from host to frame (`FrameEvents`: `context`, `theme`, `agentEvent`, `settingChanged`).
- **Methods:** the §8 API, plus:
  - from §19: `agents.stop`, `agents.resume`, `agents.fork`, `agents.answerQuestion`, `agents.resolvePermission`, `agents.configure`, `files.write`, `shell.run` and `hooks.on`/`hooks.off`;
  - from §20: `agents.tasks` and `agents.editTasks`, for the ticket-board demo;
  - `agents.subscribe`/`agents.unsubscribe`, which carry `onEvent`.
  - `ui.openAgent({ agentId, taskId? })` (`agents:read`), for the multi-thread ticket board: opens or focuses the agent's conversation (`openAgent` in `features/workspace/open.ts`) and, given a task, scrolls to the transcript item where it last changed. The UI already tracks that per task (`TrackedTask.changeKey`), so the frame needs no `transcripts:read` and never sees transcript keys.
  - `AgentSummary` gains `color` (0–7) and `archived`, and `retitled` and `archived` agent events reach frames as `status` events, so a board can color cards by thread and hide threads in Done without polling.
- **Permission checks:** `HOST_METHOD_PERMISSIONS` maps every method to the permission it needs. `network` and `hooks` are checked per call, against the origin of the URL and the event. The other constants are `CORE_COMMANDS`, `SHOW_PANEL_COMMAND_PREFIX` and `HOST_LIMITS` (50 calls/s, 1 MB messages, 10 s init, 1 MB storage).
- **The SDK:** `src-tauri/extension-sdk/muon.js` can't import TypeScript. WP-E either generates `muon.js` and `muon.d.ts` from this module at build time, or keeps them in step by hand with a test that compares method names.

### Deviations from §§4–15, and why

1. **No `emit_app` or `muon://app`.** The providers rewrite already added `EventSink::engine_event` and the `muon://engine-event` channel, and the extension events are new `EngineEvent` variants on it.
2. **`extensions` takes `project_id?` and returns `ExtensionList`** (`generation`, `safeMode`, `extensions`, `recommended`) instead of a bare array. Without it, the UI couldn't show `projectOverride`, the safe-mode banner or "Recommended for this project".
3. **`PermissionLine` is replaced by `Capability {id, group, text, detail}`** on `ExtensionDetail`, `InstallPlan` and `MarketplaceDetail`, per §19. The group drives the risk sections, and the id links each line to `newPermissions` for highlighting.
4. **`InstallRequest` gains `folder`, and `ExtensionSource` gains `folder`.**
   - Answer 6 wants Claude Code plugin folders converted on install, and a converted folder can't be a link.
   - Linking a dev folder is an install plan too (`InstallRequest::Dev`, amended 2026-12-05, audit): the consent dialog lists what it can do, and only those capability ids are granted (`DevLink.granted`). A reload that adds capabilities keeps the extension off (`ExtensionSummary.pendingPermissions`, with a problem naming them) and the UI asks again; nothing new is granted until the user allows it. `extensionAddDev` is gone. It takes Muon extensions only.
   - Suggested ⌘K labels: "Install from folder…" (copies, with consent) and "Link development folder…".
5. **`InstallPlan` gains `displayName`, `publisher` and `source`.** The dialog title needs the name, the trust notice needs the publisher (`MarketplacePublisher`: `id` is the part of the extension id before the dot, `verified` is false for files and folders), and the source carries the sha256 to show for file installs.
6. **The index's version entries require `manifest`, a URL to that version's `muon-extension.json`.**
   - The consent dialog must show exact command lines and hook matchers before anything is downloaded, and the index's counts can't do that.
   - `Expected.manifest` makes the install fail if the archive's manifest differs, so consent covers what actually installs.
7. **`CommandContribution.action` is a tagged union**, not flat optional fields. It adds `shell` with `cwd` and `confirm`, which the UI needs to show the confirmation.
8. **`PreviewContribution` is tagged by `form`** (`mapping | code`) rather than one flat shape with optional fields.
9. **`extensionId` was added to `ThemeContribution`, `CommandContribution` and `ComposerAction`,** and `UiContributions` gained `presetSuggestions` (§6 presets: the project overview suggestion).
10. **Icons are `data:` URLs or `lucide:`, never `muon-ext:`.** The list and detail views then don't depend on WP-E's scheme handler, and all marketplace traffic still goes through the engine.
11. **`add_marketplace` saves the source disabled.**
    - That keeps §17's four commands: the trust prompt's "Trust" button calls `set_marketplace_enabled(id, true)`, and "Cancel" calls `remove_marketplace(id)`.
    - The list is still the `extensions.marketplaces` setting. WP-A declares it in `preferences.rs` next to `extensions.checkForUpdates` and `extensions.autoUpdate`, which may need a new `SettingKind` for a list of objects (or an `open` JSON value). WP-C reads and writes it.
12. **`extension_set_enabled` keeps a plain `bool`.** With `project_id`, it writes that project's override. There's no "clear override"; VS Code doesn't have one either.
13. **`ExtensionSummary.reloadedAt`** gives the "last reload time" the dev row in §12 needs.
14. **`install_archive` takes `extensions_dir` and `&Expected`.** It needs to know where to install. `install_folder` was added for change 4.
15. **`Registry::effective` returns `Arc<EffectiveSet>`,** so threads can capture it cheaply.
16. **`mcp::ServerSpec.origin` and `hooks::HookOrigin`** have a `ProjectFile` case, for Answer 7 and §19's project-level hooks.
17. **The schemas** add the `hooks` category, the §19 permissions and `contributes.hooks`. `docs/marketplace-protocol.md` (§17) is the full spec of the index, packages and HTTP rules (WP-C).

### Dependencies the work packages add

Phase 0 needed no new crates.
- **WP-A:** `semver`, `sha2`, `flate2`, `tar` and `notify` (dev watcher). No `include_dir`: bundled extensions are app resources (§21).
- **WP-B:** `rmcp`, with the client, child-process and streamable-HTTP client transports.
- **WP-C:** `sha2`, shared with A. Its HTTP goes through `reqwest`, which is already a dependency.
- **WP-H:** none; the command hooks use tokio's `process`.
- **WP-E:** none on the Rust side beyond Tauri's `register_asynchronous_uri_scheme_protocol`.

### Notes for the work packages

- **WP-A:** done; see "WP-A as built" below.
- **WP-B:** Changing `Tool::name`/`description` to `&str` touches every tool. `McpManager::tools` already returns `Arc<dyn Tool>`.
- **WP-H:** done; see "WP-H as built" below. (WP-D added the `hookRan` transcript line.)
- **WP-E:** It owns `extension-host-api.ts` from here on. Everyone else imports it.

### WP-A as built (2026-12-05)

- **Modules** (`extensions/`): `manifest` (serde types, `deny_unknown_fields`, `version_range` for npm-style ranges), `validate` (every §4/§6 rule, reads the files the engine needs into a `Package`), `registry` (discovery, enablement, shadowing, settings-prefix clashes), `effective` (the `EffectiveSet`), `contributions` (manifest → wire types, shared by the effective set and the detail page), `summary` (list rows, detail, Contributions tab), `capabilities` (consent sentences), `subst`, `state`, `install`, `claude_plugin`, `migration`, `watch`.
- **Bundled extensions are resources, not `include_dir!`:** `Engine::open(root, bundled_extensions, sink)` takes `<resources>/extensions` (it took the providers folder before). `tauri.conf.json` bundles `resources/extensions/` recursively. Shipped now: `muon.building` (the `web-ui` skill and the `plain` writing style), `muon.providers` (every built-in provider, Anthropic included), `muon.stack-presets` (pnpm, npm, Rust, Python), and WP-D's `muon.themes`. A test validates every bundled extension.
- **Host API enablement** (amended 2026-12-05, audit item 6): every host API call, code hook registration and code hook call is refused for an extension that is uninstalled, invalid, off in safe mode, or turned off (globally, or in the project the call is about; a call without a project needs it on globally or in some open project). Reloading the registry drops such extensions' code hook registrations and ends their waiting calls. A corrupt `storage.json` is moved to `storage.json.corrupt` and reported as a problem, never silently emptied.
- **Discovery:** bundled (folder order), then installed from `state.json` (by `installedAt`), then dev links. One extension per id: a dev link shadows an installed copy, which shadows a bundled one. That order is also the hook order. Status `missing` covers a gone dev folder or install folder.
- **`Registry`:** `Registry::load(store, bundled_dir, generation)`, `reloaded()`, `extensions()`, `extension(id)`, `is_active(ext, overrides)`, `overrides(project)`, `safe_mode()` (state or `MUON_SAFE_MODE=1`), `global_additions()`, `effective(project)`, `summary`, `detail`, `asset(id, path)`. `effective()` reads settings.json each time, so `when` and `${setting:}` are current. The engine holds it in `Inner.extensions` (`engine/extensions.rs`'s `ExtensionRuntime`, with runtime problems and the dev watcher) and swaps it on every change, emitting `extensionsChanged`.
- **`EffectiveSet` changes:** it adds `presets()` (each with its `extension_id`) and `problems()` (set-wide problems as `(extension id, message)`, e.g. the 32 KB instruction budget). The UI's `presetSuggestions` are filled by `extension_contributions(project)`. `ExtensionSkillRoot` is `{ extension_name, bundled, dir }`, one per skill folder; `extension_id` was dropped as unused. `ExtensionInstruction` is `{ extension_id, roles, text }`; `id` was dropped. `ExtensionProvider` gains `bundled`.
- **Skills:** `skills::discover(project, personal, extension_roots)`. `personal` is `~/.muon/skills` (`Store::skills_dir`). A skill from an installed extension that loses a name clash is listed as `<extName>:<skill>`. A bundled skill is a default, so the user's own `web-ui` replaces it without a rename.
- **Prompt:** `PromptInputs.extension_instructions: &[(extension id, text)]`, rendered as `<instructions source="extension:<id>">` after `<writing_style>` and before the user's custom instructions. The writing style is the text of the style `building.writingStyle` names (`none`, or no matching active style, gives none).
- **Settings:**
  - `preferences::Additions { settings, writing_styles, color_themes, inactive_keys }` completes the registry. `load`, `with_setting` and `specs` take `&Additions`; the engine passes `Registry::global_additions()` (globally enabled extensions).
  - Keys of installed but inactive extensions are reported as `"x" belongs to Web kit, which is disabled`.
  - Extension setting keys start with the extension's name in camelCase (`web-kit` → `webKit.`), and `applies_to` is `engine`.
  - New `SettingKind::Json`, a structured value whose shape the engine checks per key. The settings page renders no control for it.
  - New keys:
    - `extensions.marketplaces` (`Json`, default `[{ "id": "muon", "name": "Muon Marketplace", "url": "http://127.0.0.1:7337/v1", "enabled": true }]`, must deserialize as `MarketplaceSource[]`);
    - `extensions.checkForUpdates` and `extensions.autoUpdate`;
    - `appearance.colorTheme` (an open enum of the contributed themes, default `muon.themes/muon`).
  - `building.writingStyle` is a closed enum (`none` plus contributed styles), default `muon.building/plain`. `building.useDefaults` and `building.webUi` are gone.
- **Migration (§13)** runs at every start and is idempotent:
  - `building.useDefaults: false` disables `muon.building`.
  - An edited `building.webUi` becomes `~/.muon/skills/web-ui/SKILL.md`, unless the user already has one.
  - Free-text `building.writingStyle` is appended to `instructions.custom` under `Writing style:` (unless it equals the bundled plain style), and the key becomes `muon.building/plain`.
  - The §13 toast isn't sent; there's no event for it yet.
- **Providers:**
  - `provider::Sources.contributed: &[ExtensionProvider]` replaces `builtins_dir`. The engine passes `effective(None).providers()`.
  - `built_in` now means "from a bundled extension", and `extension_id` is set for every extension provider. Contributed files never get a `path`, so "remove" can only delete the user's own file.
  - `Registry::file(id)` returns the extension id behind a provider.
  - The first extension (by id) keeps a provider id; the next one gets an error entry.
  - Providers are rebuilt only when the contributed definitions actually change, on reload or after `set_preference`.
- **Installs:**
  - `install_archive` accepts the manifest at the archive root or in a single top folder (`package/`, as `npm pack` makes). It keeps executable bits, so hook scripts run. Unsafe paths, links, special files, more than 5,000 entries, more than 100 MB unpacked and more than 20 MB packed are refused. Reinstalling a version replaces it atomically.
  - `install_folder` copies (skipping `.git`, refusing symlinks) and hashes the tree.
  - `install::folder_manifest(folder)` gives a folder's manifest, converted for a Claude Code plugin. There are also `uninstall`, `package_dir`, `data_dir` and `clear_staging` (run at startup).
  - `Inner::finish_install(report, source, granted)` records the install in `state.json`, keeps an update's place in the install order, deletes the replaced version and reloads.
- **Claude Code plugins** become `<author-slug or "local">.<name-slug>`:
  - `skills/*` folders with a name and description become skills;
  - `commands/*.md` become prompt commands with `send: false`, ids camelCased;
  - `hooks/hooks.json` events Muon has become command hooks. Matchers are mapped (`Bash`→`bash`, `Edit|Write`→`edit_file|write_file`, …). The command is kept as written: hooks get `CLAUDE_PLUGIN_ROOT` in their environment. In `.mcp.json` fields, `${CLAUDE_PLUGIN_ROOT}` becomes `${extensionPath}`;
  - stdio and http servers from `.mcp.json` carry over. SSE servers, agents and other unsupported parts are dropped.
- **Variables** (amended 2026-12-05, audit item 1): `${setting:<own key>}` (strings raw, booleans and numbers as JSON, lists comma-joined), `${env:NAME}` and `${extensionPath}` are substituted only where the text is data: provider files (inside JSON strings), MCP server commands, arguments, env, URLs and headers (arguments go to the program directly, never through a shell), and external agents.
  - **Shell command lines are never substituted.** Hook commands and `shell` commands are `sh -c` text, so a substituted value would be parsed as shell syntax: a setting holding `'; rm -rf ~ #` would run, whatever the quoting. They get the values as environment variables instead: `MUON_EXTENSION_PATH`, and `MUON_SETTING_<KEY>` for each of the extension's own settings, with camelCase split and other characters turned into `_` (`guardrails.extraBlockedCommands` → `MUON_SETTING_GUARDRAILS_EXTRA_BLOCKED_COMMANDS`, the default when unset). The shell expands a parameter as data, never as code, so commands write `node "$MUON_EXTENSION_PATH/hooks/guard.mjs" --extra-paths "$MUON_SETTING_GUARDRAILS_EXTRA_PROTECTED_PATHS"`, double-quoted so the value stays one argument. A `${setting:…}`, `${env:…}` or `${extensionPath}` in a command line is a validation problem that names the variable to use instead.
  - Why environment variables rather than quoting each value: quoting is only right for one lexical context (inside single quotes, double quotes or none), and the manifests already wrapped values in quotes, so the engine would have to parse shell to quote correctly. An environment variable is never re-parsed, in any context. It's also how Claude Code passes `CLAUDE_PLUGIN_ROOT`.
- **Permission presets:** `permissions::is_offerable_rule(pattern)` accepts a pattern only if it's no broader than what Muon itself would suggest.
- **Runtime problems:** `Inner::record_extension_problem(id, contribution, message)` keeps the last 20 per extension across reloads and emits `extensionProblem`.
- **Not done:** `widgets/*.json` in skills aren't validated yet. `extension_asset` doesn't serve `_sdk`; that's for WP-E's scheme handler, which knows where the SDK ships. The `muon.extension-dev` skill isn't written.

### WP-C as built (2026-12-05)

- **Where:** the client is `extensions/marketplace/` (`index`: parsing and rules; `fetch`: hardened HTTP; `search`; `sources`: the setting) and `engine/marketplace.rs` (the commands). `Inner.marketplaces` holds the cached indexes, pending plans and the last update check. Installs go through `install::install_archive`/`install_folder` and `Inner::finish_install` (WP-A).
- **Cache:** `~/.muon/extensions/.cache/marketplaces/<source-id>/` holds `index.json`, `meta.json` (URL, ETag, fetch time) and `icons.json` (icons as `data:` URLs, keyed by `<id>@<version>`). That replaces §10's single `.cache/index.json`. An index is fresh for its `max-age` (300 s by default, 24 h at most), then revalidated with `If-None-Match`; a failed fetch keeps the cached index and sets the summary's `error`. `marketplacesChanged` is emitted when sources change and whenever a search or update check actually contacted a source.
- **Version ranges are npm-style** (`>=0.2.0 <0.4.0`, `^`, `~`, `x`, `||`; commas are also accepted). `extensions::marketplace::index::engines_match` reads them. Both `engines_match` and WP-A's `validate.rs` read them with `extensions::manifest::version_range`, which also lets validation tell a malformed range (a problem) from one that doesn't match (status `incompatible`).
- **Consent from the package** (amended in §23): planning a marketplace install downloads the package and checks its sha256, and capabilities come from the package itself, provider files included, through WP-A's `capabilities()`. The install checks that the package still has exactly the capabilities the dialog showed. `granted` is the plan's capability ids. `newPermissions` is those ids minus what the installed version was granted. The detail page still lists the published manifest's capabilities, with the index's `provider:<id>` ids standing in for provider files.
- **Plans** are single-use and expire after 10 minutes. File plans unpack the archive into a scratch folder to validate it and read its provider files. If the file changes after consent, the install is refused. Folder plans use `install::folder_manifest`, which also converts Claude Code plugins.
- **Progress:** `verifying`, `installing`, then `done` or `failed` with the error. The download happens while planning (above), so installs no longer report `downloading`.
- **Updates:** `extension_check_updates` force-refetches only the sources that installed extensions came from, and offers the newest compatible version above the installed one from the install source only. The result is kept in `Marketplaces::update_for`, which fills `ExtensionSummary.update` in WP-A's listing. `Engine::open` starts a check 15 s after launch and then daily while `extensions.checkForUpdates` is on. With `extensions.autoUpdate`, updates that need no new permissions install by themselves.
- **`add_marketplace`** normalizes the URL (dropping a trailing `/` or `/index.json`), refuses a URL that's already a source, and takes the new source's id from the index `name` (with `-2`, `-3` and so on on a clash).
- **Mock marketplace:** `tools/mock-marketplace/` (`pnpm mock-marketplace`, tests `pnpm test:marketplace`). Sources are `extensions/<id>@<version>/` folders, and `build.mjs` also writes the optional `extensions/<id>/index.json`. `pnpm tauri dev` doesn't start it.
- **Hook demos** read settings from `"$MUON_SETTING_<KEY>"` arguments in their manifests and find their scripts through `"$MUON_EXTENSION_PATH"` (see "Variables" in WP-A). Booleans arrive as `true`/`false`; scripts treat an empty value as the default. WP-H runs the commands as written.

### Marketplace 1.1 as built (2026-12-05): server API, paging, local marketplace

This amends WP-C. `docs/marketplace-protocol.md` is now `muon-marketplace/1.1`: an optional server API (§6) on top of the unchanged static form, and yanked versions (§3.6).

- **Discovery:** `Marketplaces::refresh` asks `GET {base}/` for a root document first; anything else falls back to `index.json`, whose own `capabilities` also count. A source known to be static is asked for its root again only on a forced refresh (update checks, adding a source). The cache folder keeps `root.json` or `index.json`, and `meta.json` records which (`kind`).
- **Modules:** `marketplace/api.rs` (root document, search pages, URLs; pure), `remote.rs` (search pages and extension documents with an in-memory ETag cache, at most 60 s fresh, and the 429 `Retry-After` pause per source), `feed.rs` (one window per source, local or remote), `search.rs` (local search, `Window`, `Cursor`, the k-way `merge`).
- **Paging:** `MarketplaceQuery` has `cursor` and `pageSize` (50 by default, at most 200) instead of `page`; `MarketplaceResults` has `nextCursor`. The cursor is a JSON map of results taken per source. Each page asks every source for its next `pageSize` results from its own position (servers in pages of 50 or their cap, so overlapping windows hit the cache), and merges heads: by Muon's own score for text searches, so different servers' rankings never need to agree; by featured position then downloads when browsing; by the field otherwise. A failing source is left out of the page and shows its error. "Installed only" on a server source fetches the installed extensions' documents and searches them locally.
- **Details, installs, updates** use `GET extensions/{id}` for server sources (`Inner::lookup`), revalidated for detail pages and installs. A yanked version is never chosen and is refused when asked for by name; `MarketplaceVersion.yanked` shows it.
- **Default sources** are declared in `preferences::default_marketplaces()`. Release builds have none (amended 2026-12-05, audit item 9: no plain-http source is on by default for real users; the public https marketplace and signing come first, see `docs/marketplace-protocol.md` §5.2). Dev builds (`debug_assertions`) get `preferences::dev_marketplaces()`: "Muon Marketplace (local)" at `http://127.0.0.1:7338/v1` (`pnpm marketplace`, `tools/marketplace/`) and the static mock, off. A saved list whose `muon` entry still points at the mock (7337) is moved to 7338 on read, keeping the id so installed extensions keep their source, with the mock added as `muon-mock`.
- **UI:** the Marketplace list loads the next page near the end ("Loading more…"), shows the result count, starts over on a new query or filter, and refreshes what's shown in place (one call with `pageSize` = the count shown) when sources refetch or installs change (`marketplace-list.ts`).

### WP-B as built (2026-12-05)

- **Where:** `mcp/` (`mod.rs`: `McpManager`, specs, `tool_name`; `client.rs`: one connection, its process group and stderr tail; `server.rs`: lazy start, restarts, idle stop, retirement; `tool.rs`: `McpTool` and result mapping; `project_file.rs`: `.mcp.json` and approvals; `fixture.rs` and `tests.rs`: tests), `engine/mcp.rs` (which servers a project gets, loading tools, approvals, events), `engine/commands/` (`mod.rs`: commands and presets; `shell.rs`: running a command line). `rmcp` is pinned by the lockfile at 3.11.0 (the newest release at least two weeks old), with `client`, `transport-child-process`, `transport-streamable-http-client-reqwest` and `reqwest`; dev builds add `server` and `transport-io` for the test server.
- **Tools join a thread before its first step, not at `start_thread`:** starting servers is async and `start_thread` isn't (threads are restored synchronously in `Engine::open`). `ToolSet::standard(skills)` is unchanged; `ToolSet` gains `add_mcp_tools` (first call wins) and `has_mcp_tools`, and `runner::run_loop` calls `Inner::load_mcp_tools` before each step (a no-op after the first). So the list is fixed per agent for its life in this session, and restored threads start servers only when they next run. (Amended 2026-12-05: `add_mcp_tools` became `set_mcp_tools`, and a server added in Muon makes covered agents reload the list at the start of their next turn; see "Adding MCP servers" in §6.) Context agents (`ToolSet::read_only`) never get MCP tools. Subagents capture their own list the same way.
- **`Tool::name`/`description` return `&str`.** The existing tools' `&'static str` impls still satisfy it, so no tool file changed.
- **Permissions:**
  - `permissions::evaluate(mode, access, subject: Subject, rules)`, with `Subject::Command(&str)` or `Subject::Tool(&str)`, replaces the `command: Option<&str>` argument.
  - `Tool::command(input)` gives the shell command a call runs. By default it's the input's `command` field; `McpTool` returns `None`, so an MCP argument called `command` is never matched against command rules.
  - Execute calls without a command are allowed by `ProjectRules.tools`; "Always allow" offers the tool name. `Verdict::Ask.suggested_rule` is a `Rule { Edits, Command(pattern), Tool(name) }`; its `label()` is what `PermissionRequest.suggestedRule` shows, and `remember(rules, &rule)` saves it.
  - MCP tools are `Access::Execute` unless the manifest's `readOnlyTools` names them (`Access::Read`), so they ask in Ask and Auto-edit modes. `readOnlyHint` is ignored, and project servers never get `readOnlyTools`.
  - Side effect: a remote `screenshot` (Execute, no command) now offers "Always allow `screenshot`".
- **Servers:**
  - One client per (project path, server name), started on first use, with the project folder as cwd and the spec's env on top of Muon's.
  - The command and every `requires` binary are looked up first: "Needs `uvx`, which isn't installed or isn't on PATH". Startup (spawn, `initialize`, `tools/list`) times out after 60 s.
  - A crash is noticed at the next call and restarted with backoff (250 ms, doubling). More than 3 crashes in 60 s, or a failed start, marks the server failed with the last 2 KB of stderr. A failed server is retried by the first use after 60 s.
  - Clients unused for 10 minutes stop (checked every minute) and start again on the next call.
  - `set_servers` retires servers that were removed or whose spec changed. `Inner::refresh_mcp_servers` runs it for every project whenever the registry is replaced (called from `reload_extensions`), so disabling an extension stops its servers. A thread that still holds a retired server's tools gets "was removed or changed. Start a new thread".
  - Stdio servers lead their own process group, which is sent SIGTERM when a client stops and on quit (`Engine::shutdown`, inside the runtime), so `npx`/`uvx` children go too.
  - `tools/list_changed` refreshes the cached list for threads that start afterwards.
  - **MCP roots aren't sent:** the current protocol (SEP-2577) deprecates them and rmcp marks them deprecated. The project folder is the server's cwd instead.
- **Results:** text blocks joined (capped at 30,000 characters, like bash), embedded text resources included, other kinds noted as left out, `structuredContent` used when there's no content, `isError` gives an error result. The first PNG/JPEG/GIF/WebP image under the API's size limit becomes `image_for_model`. Every image is also saved as `artifact:mcp-images/<server>-<tool>-<ms>-<n>.<ext>` and listed in `images` for the UI.
- **Project servers (Answer 7):**
  - They're read from `mcpServers` in `.mcp.json`, `.claude/settings.json` and `.claude/settings.local.json`; the first file to name a server wins. `${env:NAME}`, `${NAME}` and `${NAME:-default}` are expanded, and a missing variable makes the server `invalid`. `type: "sse"` is refused. `timeoutSeconds` is honored up to 600.
  - Each needs an approval, kept in `rules/<project>.json` as `projectServers: [{ name, definition, approved }]`. A decision covers the definition exactly as written, so editing the server asks again.
  - A project server whose name an extension already uses becomes `project_<name>`.
  - A thread that starts while servers wait for approval gets a notice naming them: `AgentEvent::ApprovalsPending { message }` (the hook-file notice uses it too), which the transcript links to the project overview, where they're approved.
- **Status for the UI:** `Engine::mcp_servers(project_id)` lists extension servers, then project servers, as `McpServerStatus { name, extensionId, transport, target, state }`. `state` is `needsApproval | denied | invalid{message} | stopped | running{tools} | failed{message, stderr}`. A project server's `target` is the definition as written (env assignments, command and args, or the URL), so secrets in variables stay unexpanded. An extension server's failure is also recorded with `record_extension_problem(id, "mcpServers.<name>", message)`. The UI shows the list in the project overview (with Approve/Deny for project servers), in Settings → MCP servers for the project in front, and on an extension's Contributions tab, refetching on `mcpServersChanged` and `extensionsChanged`.
- **Commands:**
  - `extension_run_command` stays shell-only and returns `ExtensionCommandOutput`. It runs `bash -lc` in the thread's worktree (`cwd: "thread"`, which needs an active agent) or the project, with `MUON_PROJECT`, `MUON_WORKTREE`, `MUON_THREAD` and `MUON_EXTENSION_PATH` set and `tools.commandTimeoutSeconds` as the limit. Stdout and stderr are interleaved and the last 64 KB kept. A timeout kills the process group, and so does a background process holding the output 1 s after the shell exits.
  - **`confirm` is the UI's job,** as deviation 7 intended. The engine doesn't evaluate permission rules for commands: the user picked the command, and its command line was consented to at install.
  - The new `extension_run_prompt` sends a `prompt` command's text to the active agent's thread (`Queue` mode) or, with no agent, starts a thread in the project with the default options. `send: false` prompts stay in the UI (the composer). Only commands of extensions active in the project run.
- **Presets:** `extension_apply_preset` checks every pattern with WP-A's `is_offerable_rule` and adds the patterns (and `allowEdits`) to the project's rules as a union. WP-A's `extension_contributions` fills `presetSuggestions` from `detect`. It doesn't yet leave out presets that are already applied; `apply_preset` returning `Ok(false)` tells you a preset is.
- **Tests:**
  - The test binary doubles as a real stdio MCP server: `mcp::fixture` runs itself with `MUON_MCP_FIXTURE` set and the one test that serves.
  - Covered: listing, calling, images, errors, cwd and env, crash, restart and give-up, a missing binary, idle stop, retirement, tool names, the `.mcp.json` parsing and approvals, preset merging, the shell runner (cwd, env, timeout, the tail, background processes).
  - End to end (`engine/e2e/mcp.rs`): an approved project server called by a scripted model, with Ask-mode prompts, "Always allow" persisting `tools` and an image reaching the model; an unapproved server giving only a notice; an extension server whose `readOnlyTools` don't ask and which stops when the extension is disabled.
  - `engine/e2e/commands.rs` runs shell commands in the project and in the worktree, and prompts to a new and an existing thread, through a linked dev extension.

### WP-H as built (2026-12-05)

- **Modules:** `hooks/mod.rs` (`Hooks`, merging, matchers), `hooks/command.rs` (the runner), `hooks/output.rs` (stdout parsing), `hooks/project_file.rs` (project files and approvals), `hooks/tests.rs`; `engine/hook_points.rs` (which hooks apply, the runner call sites' helpers, `StopGate`, the `HookHost` the engine implements, project approval methods); `engine/code_hooks.rs` (the engine side of code hooks).
- **Which hooks run, in order:** extensions' command hooks and code hooks in registry order (bundled, installed by install time, dev), each extension's command hooks before its code hooks; then the approved project files, in the order `.muon/hooks.json` (Muon tool names), `.claude/settings.json`, `.claude/settings.local.json` (Claude Code names, mapped). They're gathered at every agent step, not captured when the thread starts: code hooks register after launch, and enabling an extension or changing one of its settings should apply from the next step. Context agents run no hooks.
- **One event:** matching hooks run one at a time. Each one's input is built from what the hooks before it decided, so `updatedInput` and `updatedPrompt` chain. The first `deny`/`block` stops the rest; otherwise `ask` beats `allow`. A rewrite isn't re-checked by hooks that already ran, so a guard should come before rewriters (bundled first helps). Every run emits `HookRan`, including failures (`ok: false`, the error as `reason`).
- **Command hooks:** `/bin/sh -c <command>` in the agent's worktree, its own process group, the `HookInput` JSON on stdin. Env: `MUON_PROJECT_DIR` and `CLAUDE_PROJECT_DIR` (the worktree), and for extensions `MUON_EXTENSION_DIR` and `CLAUDE_PLUGIN_ROOT`, plus `MUON_EXTENSION_PATH` and the extension's `MUON_SETTING_*` values (the command line itself is never substituted). Exit 0: stdout parsed (empty is proceed; non-JSON is context for `SessionStart` and `UserPromptSubmit`, ignored otherwise). Exit 2: block, stderr is the reason. Anything else, a timeout (the group is killed) or a failure to start is logged, reported once per extension and message with `record_extension_problem(id, "hooks", …)`, and treated as proceed; exit 127 is reported as a missing program. stdout and stderr are capped at 256 KB each. They don't use the processes registry: hooks need stdin and separate stdout/stderr (the registry merges them and gives foreground commands no stdin), and one run per tool call would bury the agent's own commands in the processes panel.
- **Output parsing:** Muon's flat `HookOutput`, plus Claude Code's `decision: approve|block`, `hookSpecificOutput.{permissionDecision, permissionDecisionReason, additionalContext, updatedInput}`, `PermissionRequest`'s `hookSpecificOutput.decision.{behavior, message, updatedInput}`, and `continue: false` + `stopReason` (blocks; on `Stop` it lets the agent stop). Decisions are respelled per event (`block` on `PreToolUse` is `deny`, `deny` on `Stop` is `block`) and ones the event can't take are dropped.
- **Where they run (`runner.rs`):**
  - `SessionStart`: before the first turn a thread runs since Muon started (`startup` with an empty history, else `resume`); its context joins the user message. A thread with project hook files awaiting approval gets a notice then.
  - `UserPromptSubmit`: before the first message of a turn and before each steering message. `block` drops the message with a notice; `updatedPrompt` replaces the text (the transcript shows what the agent got); context is added as `[Muon] From a <Event> hook:` notes after the message.
  - `PreToolUse`: before every call, engine tools (`task`, `ask_user`, `tasks`, …) and MCP tools included. `deny` returns an error result naming the hook and reason. `updatedInput` replaces the input. `allow` skips the permission check for this call only; `ask` prompts even when the policy allows (without an "Always allow" rule). The policy itself never denies.
  - `PermissionRequest`: after the policy decides to ask, before the prompt shows. `allow` runs the call; `deny` returns the hook's reason. Its `updatedInput` is parsed but not applied.
  - `PostToolUse`: after the call finishes and its row is final; added context and a `block` reason are appended to the result the model sees, not to the transcript's output.
  - `Stop`/`SubagentStop`: when the agent would end its run, after the task-upkeep reminder (so the tests run on settled work). `block` leaves the reason as a note and gives it another step; at most `MAX_STOP_BLOCKS` (3) per run, then a notice and the run ends. `stop_hook_active` is true after the first block.
  - `Notification`: `waiting` on a permission prompt, `ask_user` or a widget; `finished` when a thread's turn ends; `problem` when an agent reports one (`report_problem`). Run in the background.
- **Code hooks:** `extension_set_code_hooks` checks `hooks:<Event>`/`hooks:*` against the extension's grants and replaces its list (empty removes it). A call emits `extensionHookCall` and waits up to `DEFAULT_TIMEOUT` for `extension_hook_result`; no answer, `null`, or a page that went away counts as a failed run. Only extensions active in the agent's project run. WP-E's bridge still has to answer `extensionHookCall`.
- **Project hooks:** approval per file, covering its `hooks` value as written and the repository scripts its commands name (`ProjectRules.projectHooks: [{file, definition, scripts, approved}]`, next to `projectServers`); a changed file or script needs approving again (§23). `Engine::project_hooks` and `set_project_hooks_approval` are the commands. The project overview's "MCP servers and hooks" section (`src/features/project/ToolsAndHooks.tsx`) shows each file, what its hooks run, and Approve/Deny; it refetches when Muon regains focus, since no event reports a file change.
- **Bundled `muon.guardrails`:** the §20 demo with a conservative default list (`rm -rf` of `/` or home, force-push to main, `mkfs`, `dd` to a device, fork bombs, and writes to `.env*`, keys and credentials files). Piping downloads into a shell and dropping databases need `guardrails.strict`. It runs on Node, Muon's own when the user has none, and fails closed on its default list when it can't run (§22).
- **Removed:** `extensions::not_implemented`, now unused.
- **Tests:** unit tests for matchers, exit codes, timeouts, output shapes, ordering, chaining and env; e2e (`engine/e2e/hooks.rs`) for guardrails, format-on-edit, test-gate, prompt and input rewriting with `SessionStart` context, project approval and the stop cap. The Node and rustfmt ones skip when those aren't installed.


### WP-E: the frame host as built

**Files.**
- `src-tauri/src/extension_scheme.rs`: the `muon-ext` scheme. `/_sdk/<file>` comes from the app's `extension-sdk` resource folder (`src-tauri/extension-sdk/`, a bundle resource), not from `Engine::extension_asset`; everything else goes through `extension_asset`. HTML pages get `<link rel="stylesheet" href="…/_sdk/muon.css">` injected after `<head>` (or `<html>`, or the doctype) unless the manifest sets `"styles": "none"`.
- `src-tauri/extension-sdk/muon.js` and `muon.d.ts`: written by hand. `src/features/extensions/host/sdk.test.ts` checks that `muon.js` calls exactly the methods in `HOST_METHOD_PERMISSIONS` and runs it against a fake host; `sdk-dts.check.ts` fails `tsc` when a `muon.d.ts` shape drifts from `extension-host-api.ts` or `protocol.ts`. `muon.css`, `ui.js` and `react.js` are built by `vite.sdk.config.ts` (§21).
- `src/features/extensions/host/`: `bridge.ts` (one frame's end of the protocol), `permissions.ts` (the pure check), `backend.ts` (what each method does), `frames.ts` (live frames, agent and theme fan-out, code commands, hook calls), `ExtensionFrame.tsx`, `ExtensionHost.tsx` (mounted once in `App.tsx`; runs the `main` pages), `StatusItems.tsx` (in `TitleBar.tsx`), `ExtensionPreview.tsx` and `previews.ts` (code previews in `FilePreview.tsx`).
- The dock kind `extension`: `{ kind: "extension"; extensionId; panelId; threadId?; projectId?; params?; title? }`.

**Contract changes.**
1. **Engine commands for every engine-reaching call**, so the engine re-checks them: `extension_list_files`, `extension_read_file` (`files:read`), `extension_setting`, `extension_set_setting` (own declared keys, or `settings:write`), and `extension_agents(id, call: ExtensionAgentCall)`, a tagged union (`method`: `send`, `startThread`, `stop`, `resume`, `fork`, `answerQuestion`, `resolvePermission`, `configure`, `tasks`, `editTasks`) checked against `agents:write`, `agents:read` or `agents:control`. Wrappers: `extensionListFiles`, `extensionReadFile`, `extensionSetting`, `extensionSetSetting`, `extensionAgents`. Reads the UI already holds (`agents.list/get/transcript`, agent events) are checked by the bridge only.
2. **Engine permission errors start with `Permission denied`**; the bridge answers those with `permission_denied` and other engine errors with `internal`.
3. **Runtime commands:** host methods `commands.register` (`RuntimeCommand { id, title, category?, icon?, when?: "thread" | "project" }`) and `commands.unregister`, `main` only, no permission. Choosing one calls the frame's `command` with `name: id`. ⌘K reads them from the exported store in `src/features/extensions/host`: `useExtensionHost((s) => s.commands)`, filtered with `visibleRuntimeCommands(commands, { hasThread, hasProject })` and run with `runRuntimeCommand(command)`. Ids are shown qualified (`<extensionId>.<id>`); a page's commands go away with the page.
4. **`AgentEventLite` gains `{ type: "tasks"; agentId }`** (from `tasksChanged`, `agents:read`, no content), so a board can refetch `agents.tasks`.
5. **Manifest `styles`: `"muon"` (default) or `"none"`**, in the schema and `manifest.rs`.
6. **Code hooks:** the engine side (`engine/code_hooks.rs`) is WP-H's. The bridge assigns `hook-<n>` registration ids, sends the extension's full list on every `hooks.on`/`hooks.off`, clears the list when a `main` page starts or goes away (so a crashed page doesn't stall tool calls until the timeout), and answers `extensionHookCall` with the handler's result (`{}` for "nothing"), or `null` if it threw or the page is gone.
7. **Settings ownership** is the keys the extension declares (`SettingSpec.extensionId`), not a prefix test.
8. **`panel` and `code` commands** in WP-D's `runCommand` now open the panel and run the command in `main` (started on demand for `activation: "lazy"`).

**Isolation, as verified against Tauri 2.13 and wry 0.58.** §7's "Tauri rejects IPC from origins outside the capability's scope" doesn't hold for custom schemes: `Webview::is_local_url` treats every registered scheme, `muon-ext` included, as the app's own origin. What actually keeps frames away from IPC:
- Tauri's IPC script and the per-launch random `__TAURI_INVOKE_KEY__` are injected into the main frame only (`for_main_frame_only: true`), so a frame has no `__TAURI_INTERNALS__` and no key. Every IPC message without the key is dropped (`Webview::on_message`).
- The frame is sandboxed without `allow-same-origin`, so its origin is opaque and it can't read the parent, where the key lives.
- `fetch("ipc://…")` is blocked by `connect-src 'none'`; even without the CSP, Tauri's IPC protocol parses the `Origin` header, which is `null` for these frames, and refuses the request.
- `window.webkit.messageHandlers.ipc` is reachable from frames, but messages without the invoke key are dropped.
- Residual risk: CSP can't stop a frame from navigating itself to an external URL and putting data it was given into that URL. The frame component treats a second `load` as navigation, disposes the bridge and shows "This panel failed to load", so nothing more reaches it, but whatever the page already received could leak this way. Consent should treat `transcripts:read` and `files:read` as able to send what they read anywhere.

**Security check.** Automated: `bridge.test.ts` (wrong source, every row of the permission table, origins, hooks, `main`-only methods, own panels/status/commands/settings, rate limit, size cap, spoofed replies), `sdk.test.ts`, `extension_host.rs` (an installed extension granted only `agents:read` is refused shell, file writes and reads, fetch, core settings and agent control by the engine, and can't see another extension's storage) and `extension_scheme.rs` (path containment, CSP and headers). Manual: `tools/security/hostile-extension/README.md` (link it as a dev extension; every probe must read "blocked").

### Editor themes as built (2026-12-05)

`contributes.editorThemes` (§6) is built as follows.
- **Engine:** `extensions/editor_themes.rs` strips JSONC, detects the format and checks the file; `validate.rs` loads each entry into `Package.editor_themes`; `contributions::editor_themes` turns them into wire form for the effective set and the detail page. The capability id is `editorThemes`.
- **Wire types** (`protocol.rs`, generated into `protocol.generated.ts`): `ThemeAppearance` (`light | dark`), `EditorThemeFormat` (`monaco | vscode`) and `EditorThemeContribution { id, extensionId, title, appearance, format, theme }`, where `id` is `<extId>/<themeId>` and `theme` is the checked file without comments, reduced to the keys its format uses (Monaco: `base`, `inherit`, `rules`, `colors`; VS Code: `type`, `colors`, `tokenColors`). `UiContributions.editorThemes` and `ContributionSummary.editorThemes` carry them.
- **Setting:** `editor.theme` in the Editor category, default `auto`; `preferences::Additions.editor_themes` adds an option per contributed theme, described as "Light" or "Dark".
- **Bundled:** `muon.themes` contributes `muon-light` and `muon-dark` (`editor/*.json`, Monaco format). They replace the `editor` palettes its color theme used to carry, so Muon's default editor look goes through the same path as any other editor theme. The `editor` palette field on color themes is still supported, and `auto` lays it over Muon Light or Muon Dark.
- **Schema:** `contributes.editorThemes` in `docs/schemas/muon-extension.schema.json`.
- **UI:**
  - `contributions/vscode-theme.ts` converts VS Code themes (the lossy list is at its top), `contributions/editor-themes.ts` resolves `editor.theme` to Monaco theme data, and `inspector/monaco/themes.ts` holds the palette overlay.
  - `useApplyThemes` applies the color tokens and publishes the editor theme in one layout effect. Monaco's setup subscribes and calls `setTheme` synchronously, so code views, diffs and the JSON editors follow it in the same frame. The process terminal reads the app's color tokens, not Monaco's.
  - The quick picker (`features/themes/`, opened with ⌘K ⌘T, ⌘K "Color theme…" / "Editor theme…", or Settings → Appearance → Browse themes) previews the highlighted theme through a preview store that overrides the three theme settings until Enter keeps it or Esc drops it. ⌘K also lists "Editor theme: X", and the detail page shows a swatch per editor theme.

### Task-list actions as built (2026-12-05)

`contributes.taskListActions` (§6) links an agent's task list to an extension without core naming it.
- **Engine:** `manifest::TaskListActionDecl { command, title?, icon? }`; `validate.rs` requires an existing `panel` or `code` command and a `lucide:` icon; `contributions::task_list_actions` qualifies the command and fills the title and icon from it.
- **Wire types:** `TaskListAction { extensionId, command, title, icon }` (`protocol.rs`, `protocol.ts`), on `UiContributions.taskListActions` and `ContributionSummary.taskListActions` (the detail page lists them as "Task list buttons").
- **UI:** `TaskDock` renders `ExtensionTaskListActions` (`features/extensions/contributions/`), one button per extension (`taskListButtons`). It calls `runCommand(command, agentId)`, which opens a panel with `params: { agentId }` or runs a code command with `args: { agentId }`.
- **Schema:** `contributes.taskListActions` in `docs/schemas/muon-extension.schema.json`; the mock marketplace's packer checks the same rule.
- **First use:** `muon.ticket-board` 1.1 ("Board"), which also registers the runtime command "Open board" from its `main` page and uses `ui.openAgent` for its cards.

### Model profiles as built (2026-12-05)

`contributes.modelProfiles` (§6) lets data choose which model serves each smart-models tier.
- **Engine:** the shape is `provider::ModelProfile` (`provider/profile.rs`, which also checks entries); the manifest holds it as is. `validate.rs` checks ids and entries; `EffectiveSet::model_profiles()` qualifies ids as `<extId>/<id>`; `Additions.model_profiles` adds them as options of `agent.modelProfile`. The user's own profiles are the core setting `agent.modelProfiles` (same shape, ids `user/<id>`). `Registry::profile_pick` resolves an entry; `engine/routing`'s `Router` applies the chosen profile, and `engine/model_profiles.rs` picks it and summarizes every profile for the picker.
- **Wire types:** `ModelProfileSummary { id, title, description, frontier, standard, fast }` with `ProfileTierChoice { model, needsKeys }` (`protocol.rs`, `protocol.ts`); command `model_profiles`.
- **Schema:** `contributes.modelProfiles` and `$defs/modelProfile` in `docs/schemas/muon-extension.schema.json`. The capability id is `modelProfiles` (low).
- **Bundled:** `muon.providers` 1.1 contributes Claude, Gemini, OpenAI, and "Claude, Gemini for quick work".
- **UI:** `features/providers/profiles.ts` (pure, tested) words each profile's tiers and missing keys; `ModelProfileMenu` is used under the Smart toggle in the model picker and as the `agent.modelProfile` control in Settings.

### Layout profiles as built (2026-12-05)

`contributes.layoutProfiles` (§6) and the `suggest_layout` tool let extensions and agents suggest a dock layout. Nothing is applied without the user.
- **Spec:** `LayoutSpec { sidebar: PanelRef[], main: LayoutNode }` (`protocol.rs`, generated into `protocol.generated.ts`; schema `docs/schemas/layout-spec.schema.json`). A node is `{ panels, size? }` or `{ split: "row" | "column", children, size? }`. A `PanelRef` is a panel kind, or `{browser: url}`, `{thread: id}` or `{extension: "<extId>/<panelId>"}`. `thread` is the thread in focus; each further `thread` is the next most recent thread, or a new one. `crates/muon-extensions/src/layout.rs` checks the shape for both the manifest and the tool.
- **Engine:** `manifest::LayoutProfileDecl`; `validate.rs` checks ids, text, the spec and `detect.files`; `contributions::layout_profiles` qualifies ids. `UiContributions.layoutProfiles` lists them, and `UiContributions.layoutSuggestions` lists, for the asked-about project, the profiles whose `detect` files exist. The capability id is `layoutProfiles` (low).
- **Tool:** `engine/suggest_layout.rs`. `suggest_layout { profile? | spec?, title?, reason }` is offered to threads, and to a context agent while it builds a project's document, while the setting `workspace.layoutSuggestions` (default on) is on. It emits the persisted `AgentEvent::LayoutSuggested { suggestion }` and returns at once. A profile or spec already suggested anywhere in the project is refused. The reducer keeps the last one as `AgentState.layoutSuggestion`.
- **UI:** `src/features/layouts/`. `offer.ts` picks one offer per project tab: the focused thread's suggestion, then the context agent's, then (only while the tab keeps its starting layout) the first profile its files point at. Applied and passed-on offers are remembered per project (`handled-store.ts`). `resolve.ts` turns a spec into panel specs: Threads first in the sidebar, unknown kinds and the groups they empty skipped, splits deeper than 3 flattened, the focused thread always shown, a plain `browser` on the focused thread's running dev server. `apply.ts` builds the result with dockview operations (`placePanel`, `createSidebar`) and keeps panels the spec doesn't mention where they'd open by default; the replaced layout is kept with `saveLayoutBefore` for **Undo layout**. The group panels menu shows the offer (`LayoutGlyph`, title, what changes, **Apply**, **Not now**), **Layout profiles…** and **Undo layout**; ⌘K has "Apply suggested layout", a "Layout profiles" page and "Undo layout".
- **Announcing (2026-12-06):** each suggestion is a transcript item (`kind: "layout"`, which hides its `suggest_layout` tool row) and `AgentState.layoutSuggestion` holds the latest. `announce.ts` gives a live one that waits for you (`suggestions.ts`: not yours, not handled, under 10 minutes old, setting on) a toast that stays until answered, one per project: `LayoutSuggestionToast` with a `LayoutWireframe`, **Apply**, **Preview** (applies it without handling it; **Keep** or **Undo**) and **Dismiss**, closing once the offer is handled anywhere. A system notification follows while the window is unfocused and `notifications.native` is on. The thread's row shows `LayoutSuggestionMark` until it's handled.
- **Shared projects (2026-12-06):** an agent's `LayoutSuggested` replicates like any thread event, and each member's Muon announces it. "Suggest to everyone" in the "Layout applied" toast (for a layout the person picked, in a shared project, from the commenter role up) sends `shareLayout { agentId, title, spec }` (`engine/share_layout.rs`, multiplayer protocol §12.6), recorded as `AgentEvent::LayoutShared { suggestion }` in the focused thread with `by`; one per person per project every 10 seconds. It's offered like an agent's, remembered as `shared:<id>`, and never offered to its author.
- **Bundled:** `muon.layouts` 1.0: Website, Game, Backend / API, Review, Research / writing and Many agents (its README has the table).

### Sharing presets, teams and managed settings as built (2026-12-06)

`contributes.sharingPresets` and `contributes.teams` (§6), and an admin-owned managed settings file. The guide is docs/multiplayer/teams.md.
- **Engine:** `extensions/sharing.rs` holds the declarations, their checks and the qualified `SharingPreset`/`TeamInfo` wire types; `EffectiveSet::teams()` and `UiContributions.sharingPresets` carry them. `engine/teams.rs` has `Engine::teams()`, `sharing_relays()` (used by `runners/desktop_host.rs`) and `new_share_policy()` (used by `share_project`, which now takes `floor` and `dailyBudget`).
- **Managed settings:** `managed.rs` reads the file once at launch (root-owned, not group- or world-writable, checked on the open handle). `preferences::load_managed` layers it: managed values over defaults, the user's file over unlocked ones, locked keys always the organization's. `Preferences.locked` lists locked keys; `set_preference` refuses them. `engine/managed_extensions.rs` installs listed extensions at launch; `ExtensionSummary.byOrganization` marks them, and `extension_uninstall` refuses them.
- **Bundled:** `muon.sharing` 1.0: Pair with someone, Small team, Review only, Demo or class.
- **UI:** `features/multiplayer/share-presets.ts` (pure, tested) orders presets and fills the dialog; `SharePresets.tsx` draws the list and the Adjust fields. Settings rows show a lock for locked keys.
- **Example:** `docs/examples/team-extension/`.

### Skills as built (2026-12-07)

Skills get their own Skills panel, `/name` in the composer, and a way into the marketplace. The guide is docs/skills.md.
- **Engine:** `muon_harness::skills` reads SKILL.md (Claude Code's frontmatter: `when_to_use`, `argument-hint`, `disable-model-invocation`, `user-invocable`; the rest is ignored), lists every skill with the one that wins each name, and parses `/name` at the start of a line. `engine/skills.rs` lists, creates (into `.muon/skills` or `~/.muon/skills`), deletes and turns skills off, and watches the skill folders. An agent's `skill` tool reads a book that's refreshed at its next step after any change, with a "[Muon] Skills changed" note; the system prompt never changes mid-thread. A shared project's turns use the host's project and extension skills only (`projectSkills`, multiplayer protocol §9.5).
- **Marketplace:** protocol 1.2 lists each version's skills (`skills`); `pack.mjs --skills` and `cli.mjs publish --skills` make a skill pack from a folder of skills; `muon-samples.release-kit` is the sample. A skill folder with scripts adds `skills:scripts` to consent, computed from the package (`capabilities::of_folder`, used by every install plan so the plan and the installed package agree).
- **UI:** the Extensions view shows a pack's skills on its row and, before an install, on its overview; `browseSkills()` (`features/extensions/browse.ts`) opens the Marketplace filtered to skills.

### Fixes before step 1 of the API expansion (2026-12-07)

From `docs/extension-api-audit.md` §2:
- **No extension switches an agent to Full auto.** `agents.configure` refuses `mode: "fullAuto"` with `permission_denied`, for every extension, bundled ones included, since none needs it: the bridge (`permissions.ts`) and the engine (`extension_host.rs`, `switches_to_full_auto`) both check. It takes Ask and Auto-edit. The `agents:control` consent line now says what it allows: "Stops, resumes and forks agents, answers their questions and permission prompts, edits their task lists, and changes their model, effort and mode: Ask or Auto-edit, never Full auto". The SDK types `configure`'s options as `Partial<ConfigurableOptions>`.
- **Frames get the request ids `agents.answerQuestion` and `agents.resolvePermission` need.** `AgentSummary.waiting` is `WaitingFor { requestId, kind: "question" | "permission", title } | null`, and the lite event `{ type: "waiting", agentId, ...WaitingFor }` comes with each `permissionRequested` and `questionAsked`; `permissionResolved` and `questionAnswered` send a `status` event, whose summary has `waiting: null`. `title` never says what's asked ("Needs your permission", "Has a question"). With `transcripts:read`, `permission { tool, title, detail }` and `questions` (with options) are added. `engine/e2e/extensions.rs` answers a question and a permission prompt through a dev extension.
- **`ui.openUrl` follows `links.openIn`** through `openLink`, like Muon's own links: usually Muon's browser panel, or the default browser. The contract, SDK types and §8 say so now.

### Extension API step 1 as built (2026-12-07)

Step 1 of `docs/extension-api-audit.md` §4: thread events, organizing threads, and more UI that Muon draws. Muon draws every new surface, menus and toast buttons run commands only on a click, nothing deletes, and no extension can put an agent in Full auto.

**Lite events** (`AgentEventLite`, after `agents.subscribe`, `agents:read`), mapped in `host/agent-summary.ts` (`toEventsLite`, which now returns a list, and `toProjectEventLite`):
- `waiting { agentId, requestId, kind, title }` (see "Fixes before step 1").
- `checkpoint { agentId, turn }`; `merge { agentId, state: MergeState | null }` from `mergeChecked`.
- `fileEdited { agentId, path? }`: a finished call that changed a file (its result has a patch), a person's save in a shared project (`fileEdited`), or a discard. `path` only with `transcripts:read`.
- `tasks { agentId, tasks }`: the `tasks` event carries the whole list now, so a board needn't call `agents.tasks` again.
- Project events, carrying only the project id: `filesChanged` (from `EngineEvent::FilesChanged`, for the checkout or a thread's worktree, so only while Muon watches that folder), `memoryChanged`, `contextChanged`, and `skillsChanged` (`projectId: null` for personal or extension skills). `frames.ts` sends them to subscribers that see the project.

**Organizing threads** (`threads:organize`, Muon group: "Renames your threads, files them in folders and moves them to Done"). New `ExtensionAgentCall` variants, checked in the thread's project like the others:
- `rename { agentId, title }` (at most 200 characters; locks the title like a manual rename), `archive { agentId, archived }`, `pin { agentId, pinned }`.
- `moveToFolder { agentId, folder: string[] | null }`: names from the top level, found ignoring case or made (`Engine::move_thread_to_folder_path`, using auto-grouping's `ensure_folder_path`); null is the top level. Locked like a manual move.
- `startThread` (still `agents:write`) gains `base?` (a branch or commit, through `create_thread_from`), `folder?` (as above, checked before the thread is made) and `mode?`, Ask or Auto-edit; `fullAuto` is refused in the bridge and the engine (`switches_to_full_auto`).
- `engine/e2e/extensions.rs` drives all of them through a dev extension, and `extension_host.rs` shows `evil.probe` and `evil.control` (with `agents:control`) refused each one.

**Manifest** (`manifest.rs`, `validate.rs`, the schema, `tools/mock-marketplace/lib/manifest.mjs`):
- `menus: { thread | file | tab | folder: [{ command, when? }] }`, at most 4 items per menu. Wire type `MenuContribution { extensionId, menu, command, title, icon, when? }` on `UiContributions.menus` and `ContributionSummary.menus`. The builders (`agents/agent-menu.ts`, `inspector/file-menu.ts`, `workspace/panel-tab-menu.ts`, `agents/folder-menu.ts`) add `extensionMenuGroup(kind, target)` (`contributions/menu-items.ts`). Choosing an item runs the command for the target with `runCommand(command, target)`: a panel opens with the args as params, a code command gets them as args, a prompt goes to that thread (a folder's starts one in its project), a shell command runs in that thread's worktree. Args: thread `{ agentId }`, file `{ threadId, path }`, tab `{ kind, agentId?, path? }`, folder `{ projectId, folderId, name }`. Implied capability `menus` (low): "Adds items to thread and file menus", naming the menus.
- `commands[].when` and `menus.*[].when`: a clause over `thread.hasBranch`, `thread.status`, `thread.archived`, `file.ext`, `file.isFolder`, `tab.kind` and `project.shared`, each alone, with `!`, or with `==`/`!=` against a plain value, joined by `&&` and `||`, at most 200 characters. No parentheses, and nothing is evaluated as code. `crates/muon-extensions/src/when.rs` holds the grammar as one pattern, which is the schema's `$defs/when`; `contributions/when.ts` evaluates it (`&&` before `||`); `docs/schemas/when-clauses.json` has the cases the Rust validator, the UI and the packer are all tested against. A command's `when` applies in ⌘K, on composer buttons, under `/` and in menus (with the item's own).
- `commands[].slash`: a prompt command's name under `/` in the composer, next to skills (lowercase, at most 32 characters, once per extension). Picking it puts the prompt in the composer, with `{{thread.title}}` filled in (`contributions/prompts.ts`, `skills/slash.ts`'s `SlashOption` rows). Claude Code plugins' `commands/*.md` get one from their file name, as Claude Code starts them.
- `threadMarks: [{ id, icon, tooltip }]`, at most 4, `lucide:` icons only. `ThreadMarkContribution` on `UiContributions.threadMarks`. Implied capability `threadMarks` (low): "Shows marks on your threads".

**Host calls** (`extension-host-api.ts`, `host/backend.ts`, checked in `host/permissions.ts`):
- `ui.setThreadMark(agentId, markId, on)`: own marks, on a thread the extension sees. Kept per thread in `host/marks-store.ts` (localStorage, so a mark like "PR open" survives a restart until the extension changes it); a mark shows only while its extension contributes it (`contributions/thread-marks.ts`, drawn by `ThreadMarks.tsx` on the thread's row).
- `ui.setBadge(panelId, count)`: own panels; a neutral count on the panel's activity bar icon (`sidebar/views.ts` `extensionBadges`). Not kept across restarts.
- `ui.toast({ actions })`: up to 2 buttons, each `{ label, command, args? }` naming a command the extension may execute, checked when the toast is asked for and run on a click.
- `ui.notify(title, { body? })` (`notifications`, low: "Sends you system notifications"): titled "<extension name>: <title>", sent only while Muon isn't focused and `notifications.native` is on, and at most 3 a minute per extension (`host/notify.ts`). Resolves to whether it was sent; over the limit, `rate_limited`.
- `ui.pick(title, items, { placeholder? })`, `ui.confirm(title, { message?, confirmLabel? })`, `ui.input(title, { message?, value?, placeholder? })`: Muon's dialogs (`host/HostDialogs.tsx`), each naming the extension above its title, one open at a time per extension (`host/dialogs.ts`). They resolve to the picked value (or label), whether confirmed, or the text; cancelling gives null (false for confirm).
- Core command `muon.mergeThread { threadId? }` (`agents:read`): opens "Merge into main?" (`merging/MergeThreadDialog.tsx`), which says what would merge and offers Merge (or Commit and merge) when there's work to merge. Merge asks the thread's agent to merge the branch into the checkout, and Muon records it when that turn ends. Resolves to true once merged, false when it wasn't, null if cancelled.

**Moved, and what stayed:**
- The web UI line in the thread and subagent prompts (`prompt.rs`) is now `muon.building` 1.1's `instructions/web-ui.md`, so it leaves with the extension that has the skill.
- PR helper 1.2 marks a thread whose pull request is open (`prOpen`, set by its panel whenever it looks) and puts Open PR in a thread's menu while the thread has its own branch and isn't in Done.
- Ticket board 1.2 takes changed task lists from their `tasks` events instead of reading them again, and redraws only when a thread's name, color or place changes.
- **Merge reminders stay in core.** Moving them would change what they do or need more API than they're worth (about 100 lines): they read two core settings (`threads.mergeReminderHours`, `threads.whenFinished`), which an extension could only read with `settings:write` or after moving the settings out of the Threads section; they remind about threads in joined projects where you may merge, which frames can't see; and they need each thread's merge state at launch, when it stopped and whether messages are queued, none of which summaries carry. `muon.mergeThread` and toast buttons let a third-party reminder work the same way for the user's own projects.

**Samples and checks:** `muon-samples.thread-tidy` (mock marketplace) files threads in folders with `ui.pick`, adds ticket numbers with `ui.input`, moves idle threads to Done after `ui.confirm` with an Undo toast button, and marks idle threads; `pnpm test:marketplace` checks its manifest and logic, and the Rust validator accepts it. `tools/security/hostile-extension` has a row for each new call it must be refused.

### Extensions on runners (2026-12-05)

Threads can run on a runner, another `Engine` that may be on another machine (docs/remote-runners.md). A runner loads the bundled extensions and those installed in its own data dir; project extensions come with the repository. What runs in the desktop's webview (panels, frames, and code hooks registered by an extension's `main` page) only reaches threads on this computer for now. Remote runners' MCP servers, manifest hooks, skills and providers are their own. See §13 of that doc.

## 19. Amendment: more powerful extensions, with clear consent (2026-12-05)

The user wants extensions to be "relatively powerful". The rule changes from "keep risky capabilities out" to "allow them, tell the user exactly what each one can do, and they install at their own risk". This supersedes the "hooks that rewrite messages, tool calls or permission verdicts" exclusion in §6 and the "possible later" hooks line.

### Hooks in v1
These are lifecycle hooks compatible with Claude Code's model, so Claude Code plugin `hooks.json` files import as-is (see Answer 6).

| Event | When | Input (JSON on stdin or as a call argument) | A hook may return |
|---|---|---|---|
| `SessionStart` | a thread starts or resumes | thread, project, cwd | `additionalContext` |
| `UserPromptSubmit` | before a user message reaches the agent | message text, attachments metadata | `block` + `reason`, `additionalContext`, rewritten `prompt` |
| `PreToolUse` | before any tool runs (matcher on tool name, e.g. `bash`, `edit_file\|write_file`, `mcp__*`) | tool name, input, agent | `decision: allow \| deny \| ask` + `reason`, modified `input` |
| `PermissionRequest` | before Muon asks the user | the request | `allow` / `deny`, which answers for the user |
| `PostToolUse` | after a tool finishes | tool name, input, result summary and output | `additionalContext` for the agent, `block` + `reason` (the agent sees it as feedback) |
| `Stop` / `SubagentStop` | an agent is about to end its turn | agent, last reply | `block` + `reason`, which keeps the agent working with that reason as a note |
| `Notification` | the agent waits on the user, finishes, or reports a problem | kind, agent | nothing |

- **Two kinds:**
  - **Command hooks** (`"type": "command"`) run a shell command in the worktree with the JSON on stdin. Exit code 0 means proceed and stdout JSON is parsed for the fields above; exit 2 means block with stderr as the reason. They have a timeout (default 60s, max 600s).
  - **Code hooks** come from an extension's background page: `muon.hooks.on(event, matcher, handler)`. The bridge awaits the handler's result with the same timeout.
- **Ordering:**
  - Hooks run in a deterministic order: built-in, then extensions by install order, then project.
  - The first `deny` or `block` wins. Input rewrites chain.
  - Every hook run is an event (`HookRan { extensionId, event, ok, decision, ms }`), so the transcript shows a small "hook" line when a hook blocked, rewrote or added context. The user always sees when an extension changed something.
- **Engine:** a `hooks` module wraps tool execution, permission prompts, prompt submit and turn end in `runner.rs`.
- **Project-level hooks** (`.muon/hooks.json` or `.claude/settings.json` hooks) need a one-time approval per project, like project MCP servers.

### More API power for code extensions
Add these to §8, each behind its own permission:

| Permission | Grants |
|---|---|
| `hooks:<event>` | register code hooks for that event (`hooks:*` for all) |
| `agents:control` | stop, resume and fork agents; answer the agent's questions and permission prompts; set an agent's mode or model |
| `files:write` | write files in worktrees and artifacts |
| `shell` | run shell commands in a worktree, under the same timeout and output caps as the bash tool |
| `settings:write` | change any Muon setting, not only its own namespace |
| `network:*` | fetch any origin, instead of the declared ones |

### Consent: tell the user exactly, then let them decide
- **The install dialog** lists every capability in plain language, grouped by risk.
  - **Can change what agents do:** hooks that can block, rewrite or auto-approve. Each event is listed with its matcher, e.g. "Runs before every `bash` command and can block it or change it".
  - **Can run code on your computer:** command hooks, MCP servers, shell commands and the `shell` permission, showing the exact commands.
  - **Can read or send your data:** transcripts, files and network origins, naming the hosts.
  - **Can change Muon:** `agents:control` and `settings:write`.
  - **Low risk:** themes, skills, instructions and the like.
- **High-risk capabilities** (any of the first four groups) show a clear notice: "This extension can [summary]. Install it only if you trust [publisher]." Install stays the primary action. A "Don't show again for this publisher" checkbox is not offered.
- **The detail page** shows the same capability list at any time, and Settings → Extensions shows a per-extension "What it can do" summary.
- **Updates** that add any capability always re-ask, with the new items highlighted.
- **Safe mode:** a ⌘K command and a launch flag start Muon with all non-bundled extensions disabled, as in bb.

## 20. Amendment: demo extensions that do real work (2026-12-05)

The user asked for demo extensions "that actually do something". The §11 samples mostly prove the contribution points. Keep those as small fixtures for tests, and add this set as the featured demos. Each one solves a real problem when installed, has a README with a 30-second "try it" section, and has a test or a scripted e2e check that it works. They're built from source folders in `tools/mock-marketplace/extensions/`, need no paid services, and fail with a clear problem message when a binary like `uvx` or `node` is missing.

| Demo | What the user gets | Uses |
|---|---|---|
| `muon-samples.format-on-edit` | After every agent `edit_file` or `write_file`, runs the project's formatter on that file: prettier, `cargo fmt`, ruff or gofmt, detected from the project files. The agent is told when the formatter changed something. | `PostToolUse` command hook (matcher `edit_file\|write_file`), settings |
| `muon-samples.guardrails` | Blocks dangerous shell commands (`rm -rf /`, force-pushing to main, `curl … \| sh`, dropping databases) with a reason the agent sees. Also blocks writes to `.env*` and secrets files. The block lists are configurable. | `PreToolUse` hooks (bash, edit_file, write_file), settings |
| `muon-samples.test-gate` | When an agent tries to finish a turn, runs the project's tests (detected command, configurable). If they fail, the agent keeps working with the failure output as feedback, up to N attempts. | `Stop` hook, settings |
| `muon-samples.cost-guard` | A live spend panel per project: cost per thread and model, and today/week totals. Status-bar spend. It optionally stops agents over a budget, with a toast. | code tier: a panel, `main` with status items, `agents:read`, `agents:control`, storage |
| `muon-samples.pr-helper` | A "Open PR" composer action and command: pushes the thread's branch and opens a GitHub PR with a description the agent writes from the diff, using the `gh` CLI. A PR panel shows status and checks. | prompt command + shell command, a panel (`shell`, `agents:write`) |
| `muon-samples.web-research` | Lets agents fetch and read web pages and docs through the `fetch` MCP server, with a skill that tells them when and how to cite sources. | MCP server, skill |
| `muon-samples.session-notes` | When a thread finishes, writes a short markdown summary (what changed, decisions, follow-ups) to `.muon/notes/<date>-<thread>.md` in the project. `SessionStart` injects the latest notes as context, so new threads know recent history. | `Stop` + `SessionStart` hooks, a prompt command, `files:write` |
| `muon-samples.ticket-board` | A panel that turns a thread's task list (the `tasks` tool) into a small kanban board, with drag between columns. Edits go back through the host API. | code tier: a panel, `agents:read`, `agents:control` |
| `muon-samples.local-models` | Ollama and LM Studio as providers, with a panel that shows which local models are pulled, plus a "Pull model" button. | providers, a panel, `network:http://localhost:11434`, `shell` |
| `muon-samples.claude-code-plugin` | A real Claude Code plugin folder (skills, `commands/*.md`, `hooks.json`, `.mcp.json`) that installs through the Claude Code import path, proving compatibility. | import path |

Work package changes:
- **WP-C** owns the declarative and hook demos.
- **WP-E** (iframe tier) owns `cost-guard`, `ticket-board` and the panels of `pr-helper` and `local-models`.
- **A hooks work package** (WP-H, new, next to WP-B) owns the engine `hooks` module and the `runner.rs` wiring. Its tests run `guardrails`, `format-on-edit` and `test-gate` end to end with a scripted model.

## 21. Amendment: extensions first, and a shared design system (2026-12-05)

### Build first-party features as bundled extensions
New rule (also in `CLAUDE.md`): if a feature can be an extension, it ships as a bundled first-party extension (`muon.*`, enabled by default, can be disabled but not uninstalled). Core keeps only what extensions can't do: the engine loop, agents, threads, git, permissions, the dock and the extension host. When a feature needs something the API lacks, extend the API instead of putting the feature in core. This supersedes the "stays core" column in §13 where an item can move.

Bundled extensions for v1, all under `src-tauri/resources/extensions/<id>/`:

| Extension | Contents |
|---|---|
| `muon.building` | the web-ui skill, writing styles, building defaults |
| `muon.providers` | every built-in provider definition, Anthropic included |
| `muon.themes` | the default light and dark themes (tokens plus the Monaco palette), so themes are one mechanism |
| `muon.mermaid` | `.mmd`/`.mermaid` preview mapping and renderer (code tier). The inline chat rendering calls the same renderer through a preview contribution for fenced `mermaid` blocks, which adds a "fenced-block renderer" contribution point |
| `muon.git` | git commands (pull, prune merged `muon/` branches, log graph), as shell commands |
| `muon.stack-presets` | permission presets for Node, Rust and Python (from the §11 sample) |
| `muon.guardrails` | the §20 guardrails hooks, enabled by default with a conservative list, as a first-party safety net |
| `muon.screenshot` | the screenshot tool as a bundled MCP server, if WP-B's MCP support makes that cheap; otherwise it stays core for v1 |
| `muon.web-research` | the §20 Web research demo: the `fetch` MCP server (pinned `mcp-server-fetch`, run with `uvx`) and the web-research skill |
| `muon.mcp-setup` | the `mcp-setup` skill: finding a server's official install line, stdio versus http, naming secrets, and checking a server after `add_mcp_server` |
| `muon.pr-helper` | the §20 PR helper demo: Open PR (composer action), status and push commands, and the Pull request panel (code tier, `gh`) |
| `muon.cost-guard` | the §20 Cost guard demo: the Spend panel, today's spend in the title bar and an optional daily budget, off by default (code tier) |
| `muon.ticket-board` | the §20 Ticket board demo, grown into the project's Board: every active thread's task list and its subagents', by status or by thread, with a "Board" button next to each task list (`taskListActions`) (code tier) |

Each package moves its own feature: WP-A does the provider and building moves (WP-F is folded in), WP-D/E handle themes and Mermaid, and WP-C/H handle git, presets and guardrails.

### Samples that became built-ins
A bundled manifest may list `supersedes: ["<id>", …]` (refused for any other source). An installed (not dev-linked) copy of a listed id gets the problem "Superseded by <name>, which is now built into Muon. This copy is turned off; uninstall it.", so it's inactive and shows `!` with Uninstall, and it doesn't count for settings-prefix clashes. Web research supersedes `muon-samples.web-research` and `muon-samples.fetch`, PR helper and Cost guard their samples. The three samples left the mock marketplace (and so the local marketplace's seed); `fetch` stays as a fixture.

### Managed runtimes
Programs that extensions need and Muon can provide are installed on first need, not shipped in the app (`crates/muon-core/src/runtimes/`, engine side in `engine/runtimes.rs`). They are uv and Node (§22); each is a pinned release per platform (both Mac architectures, Linux x86_64 and arm64) from the project's official downloads, with sha256 values recorded in code. Bundling uv as a sidecar would add about 70 MB to a universal app for one extension, need re-signing and notarizing a third-party binary, and tie uv updates to app releases; the on-demand copy downloads only the user's architecture (about 15 MB) and isn't quarantined, and offline first use fails either way, since `uvx` itself downloads the server.
- **Resolution:** PATH first. Otherwise a stdio MCP server whose command or `requires` names `uv`/`uvx`, or a command hook or shell command whose words do, gets `~/.muon/runtimes/uv/<version>/` first on PATH (MCP: the command and `requires` become that path) and `UV_CACHE_DIR=~/.muon/runtimes/uv-cache`, `UV_PYTHON_INSTALL_DIR=~/.muon/runtimes/uv-cache/python`. The user's own uv keeps its own cache.
- **Install:** download to a staging folder, verify sha256, unpack only the named regular files (links skipped, paths leaving the archive refused), rename into place, remove other versions. Concurrent first uses share one download and its failure.
- **Progress:** `EngineEvent::RuntimeSetup { runtime, extensionId, phase: downloading | ready | failed, received, total, error }`. The extension row reads "Setting up uv… 40%"; the thread's activity reads "Setting up uv for Web research…". A failure is the runtime problem `runtimes.uv`, with Retry (`setup_runtime`) on the extension page, and a notice in the thread, which goes without that server.
- **Setting:** `runtimes.autoInstall` (default on). Off, nothing downloads and the missing program is reported as before.
- **Tests:** a local HTTP server, never the network; in `cfg(test)` the engine's downloads point nowhere and bundled MCP servers don't start.

### Design system for extensions
Extension UI should look native without reinventing components. The SDK (§8) ships it, served from `muon-ext://…/_sdk/`:
- **`muon.css`:** the design tokens (the same CSS variables as `src/index.css`, live-updated on theme change through the bridge) plus framework-free classes for the core components: button variants, input, textarea, select, checkbox and switch, card, list rows, badge, table, tabs, tooltip, the status glyph, kbd, empty state, and spacing and type scales. Generated from the app's Tailwind build, so it can't drift.
- **`ui.js`:** standard web components (`<muon-button>`, `<muon-input>`, `<muon-select>`, `<muon-switch>`, `<muon-dialog>`, `<muon-menu>`, `<muon-tooltip>`, `<muon-status>`, `<muon-markdown>`, `<muon-code>`) that work with any framework or none.
- **`react.js` + `react.d.ts`:** an ESM build of Muon's own shadcn components (`src/components/ui`) and a few app components (StatusGlyph, Markdown, CodeView), bundled with React, for authors who use React. It's loaded with `import { Button } from "muon-ext://…/_sdk/react.js"`.
- **Opt-in:** none of it is required. `muon.css` is injected automatically unless the manifest sets `"styles": "none"`.
- **Docs:** a gallery page in the SDK docs, and the demo extensions use it.

WP-E owns the SDK build. Add a Vite library build target that emits `_sdk/muon.css`, `ui.js` and `react.js` into `src-tauri/extension-sdk/`.

## 22. Amendment: guards that can't run (2026-12-05)

A security review found that Guardrails was off on any Mac without Node. Its hooks ran `node …` through the shell, so with no Node the hook exited 127, the call was allowed, and the failure showed only on the Extensions page. PATH lookup also meant that a relative PATH entry (`.`, `node_modules/.bin`), resolved from the agent's worktree, could supply a different `node` or `git`.

### Node is a managed runtime
Node joins uv in `runtimes/` (`runtimes/node.rs`): an LTS release at least two weeks old, the official `nodejs.org` `.tar.gz` for both Mac architectures and Linux x86_64 and arm64, with sha256 values from the release's signed `SHASUMS256.txt`. Only `bin/node` is unpacked (npm and npx are links into `lib/`, which are skipped); the extractor now also finds programs in `<folder>/bin/`. The download is about 58 MB and happens only when the user has no `node`. Resolution is as for uv: PATH first, so a user's own Node always wins, and a hook whose command names `node` gets Muon's copy when there's none. Extensions keep calling `node`; no manifest change is needed.

Rejected: porting the guard to declarative rules evaluated by core (a rule language big enough for Guardrails' token checks and settings would be the guard moved into core), code hooks (they run in the desktop's webview, so threads on runners would lose them, §18), and Bun or Deno (zip archives, and users with Node would still download one).

### Absolute PATH only
Command hooks get Muon's PATH with only its absolute entries, and runtime lookups skip relative ones (`child_env::absolute_entries`). A hook's `node`, and the `git` that `guard.mjs` runs, can't come from the worktree. Agents' own shell commands keep the user's PATH as it is.

### `failClosed`: what a guard blocks while it can't run
A `PreToolUse` command hook may declare `failClosed`, a map from a tool-input field to regexes:

```json
{ "type": "command", "command": "node \"$MUON_EXTENSION_PATH/hooks/guard.mjs\"", "failClosed": { "command": ["\\bmkfs\\b"] } }
```

When the hook can't run (its program is missing, its runtime can't be set up, it times out or exits with a code other than 0 or 2), a call whose field matches one of the regexes is denied, with a reason that tells the agent to ask the user; every other call proceeds unchecked, as before. Other events refuse the field.

Why per call rather than all or nothing: failing open on everything is what made the guard silently useless. Failing closed on every `bash` and file write would stop all work on a machine without Node until it's fixed, for a check that almost never fires. The commands a guard exists to stop can be told apart without the guard, coarsely, so only those wait for it. The patterns may over-match (a force push to any branch and any `.env*` file, where the guard itself allows force pushes to other branches and `.env.example`), which is the safe direction. Settings-dependent rules (`guardrails.strict`, extra commands and paths) aren't covered, since the patterns can't read settings.

### The notice
While a guard can't run, its extension's summary carries `guardOff { reason, runtime }`, set when the hook fails and cleared when it runs again or its runtime is set up. The UI shows one quiet line under the title bar, in every view: "Guardrails can't run: couldn't set up node. What it checks is blocked; the rest runs unchecked." with "Set up node" (`setup_runtime`) when a runtime would fix it, and "Details" for the extension page. The transcript's hook line reads "couldn't run and blocked a tool call". At launch, Muon sets up the runtimes that guard hooks name, so Node is ready before the first call, and a guard that can't be readied shows its notice before any agent runs.

## 23. Amendment: consent that covers what runs (2026-12-05)

A security review found places where what an extension or project file could do went past what the user saw when they agreed to it. These are the rules now.

### Capability ids carry their details
A contribution's capability id ends in a hash of its details (§18 table): the hook command and matcher, the shell command, an MCP server's command line, URL, headers and `readOnlyTools`, a provider's `baseUrl`, an external agent's URL, what it shares and which files it reads without asking. An update or a dev reload that changes any of them has a new id, so it asks again, like a new capability, and auto-update stops for it. The plan marks such a capability "Changed" and shows its old details (`Capability.previousDetail`). Grants recorded before the hashes existed (`mcp:fetch`, and `hooks:<Event>` for command hooks) cover the installed package as it is, since Muon unpacked it from what was consented to.

Every installed, managed and dev extension is checked against its grants when the registry loads: one that can do more than was granted stays off with a problem, instead of running with more than the user saw. Bundled extensions are trusted with what they declare.

Command hooks have their own id, `commandHooks:<Event>#…`: a hook that runs before `bash` calls doesn't let the extension's code register hooks that see every call. Code hooks still need the declared `hooks:<Event>` or `hooks:*`.

Skills, instructions and writing styles are in the "Can change what agents do" group: agents act on what they're told, in Auto-allow without asking.

### Consent comes from the package
Planning a marketplace install downloads the package, checks its sha256 and computes the capabilities from its manifest and provider files; the index's list is only a hint for the badge in the Updates list. The install checks that the package has exactly the capabilities the dialog showed, for files and folders too.

### Providers
The built-in providers' ids are reserved (§6 `providers`), and keys are bound to the provider they were entered for: the built-in ones by id, as before, and another extension's as `<extension id>/<provider id>`. Keys saved for another extension's provider before this need entering again.

### Environment variables
An extension declares each environment variable it reads, as `env:NAME` in `permissions`: `${env:NAME}` in MCP servers, provider files and external agents, a provider's `auth.env`, and an external agent's `env` auth. Consent shows each one ("Reads $GITHUB_TOKEN from your environment"). Muon's own key variables (the built-in providers' `*_API_KEY` names and AWS credentials) can't be declared. Bundled extensions and the servers the user adds to `user.mcp` (checked when added) don't declare them.

### Project hooks and servers name scripts
A project hook's or `.mcp.json` server's command line often runs a script from the repository (`bash .claude/hooks/check.sh`, `node ./mcp/server.mjs`). The approval records the sha256 of each script the command line names (`hooks/scripts.rs`): a script that changes in the project asks again, and a hook whose script differs in the agent's worktree doesn't run, with a problem saying so. The alternative, running project hooks from the user's checkout, would leave hooks that read the worktree wrong and still trust a script anyone with commit access can change. Only the named scripts are covered, not what they load.

### Extensions turned off in a project
Calls that act on an agent (`agents.send`, `stop`, `tasks`, …) are checked in that agent's project, and `startThread` in its target project. `agents.list`, `get` and `transcript`, and forwarded agent events, leave out agents of projects where the extension is off (`extensionProjects`).


## 24. Amendment: persistent command hooks (2026-12-08)

Guardrails' hooks started `node` for every `bash`, `edit_file` and `write_file` call: about 48 ms per call, before the tool ran, which a long turn pays dozens of times. A command hook may now set `"persistent": true`. Muon starts it once and keeps it running (`hooks/served.rs`): with `MUON_HOOK_PERSISTENT=1` in its environment, it reads one hook input per line on stdin and answers each with one line of JSON, `{"exitCode": 0 | 2 | …, "stdout": "…", "stderr": "…"}`, how a one-shot run would have ended. Both kinds go through the same mapping, so they block, rewrite, add context and fail the same way, and hooks still run one at a time in their fixed order, each answer awaited before the next hook or the tool.

- **One process per command, folder and environment:** each agent worktree and each set of the extension's settings gets its own process, so it sees what a one-shot run would. Calls to one process take turns.
- **Stopped** when it doesn't answer within the hook's `timeout`, writes anything that isn't an answer, or the turn is stopped mid-call (the call fails as a one-shot run's would, so `failClosed` applies); after 10 idle minutes; and when Muon quits, which closes its stdin. One that ends without answering failed, whatever its exit code: blocking takes an answer.
- **Rejected:** code hooks (they run in the desktop's webview, so threads on runners would lose them, §22) and rules evaluated by core (§22).

Guardrails is persistent; `guard.mjs` serves when `MUON_HOOK_PERSISTENT` is set and runs once otherwise.

# Mock marketplace

The reference implementation of [`muon-marketplace/1`](../../docs/marketplace-protocol.md), and Muon's default extension source during development. Plain Node 20+, no dependencies.

It is a static fixture for testing clients. For a marketplace with server-side search, publishing and yanking (`muon-marketplace/1.1`, port 7338), see [`../marketplace/`](../marketplace/).

```sh
pnpm mock-marketplace        # build dist/ and serve http://127.0.0.1:7337/v1
pnpm test:marketplace        # tooling tests, every demo's hook-script tests, and ../marketplace's tests
```

`pnpm tauri dev` doesn't start it. Run it in a second terminal when you work on extensions. Without it, the Extensions view shows the source as unreachable and everything else works.

## Files

| File | What |
|---|---|
| `extensions/<id>@<version>/` | Extension sources, one folder per version. `build.mjs` packs every folder with a `muon-extension.json`; Claude Code plugin folders are skipped (install them with "Install from folder"). |
| `catalog.json` | Marketplace metadata the manifests don't carry: categories, featured ids, verified publishers, download counts and publish dates. |
| `build.mjs` | Packs everything into `dist/v1/` and writes `index.json`. Fails on any invalid manifest. |
| `server.mjs` | Static server for `dist/` with ETags, 304s, `Cache-Control` and JSON errors. `--port`, `--root`, `--delay-ms <n>` (slow downloads, to watch progress), `--fail <id>` (serve that extension with a bad sha256). |
| `pack.mjs` | Author tool: `node pack.mjs <folder> --out <marketplace root>` writes one version's files and prints its index entry. Deterministic. With `--skills <folder of skills> --id <publisher.name>` it first makes the folder a skill pack: a `muon-extension.json` with only `contributes.skills`, and a README listing the skills (below). |
| `validate.mjs` | Checks a marketplace (folder or URL), a `.tgz` or an extension folder against the protocol, and a URL whose root document advertises the server API at the server level too. With no argument, checks `dist/v1`. |
| `lib/` | The shared pieces: a small JSON Schema validator, deterministic tar, semver ranges, manifest rules. |
| `test/` | `tooling.test.mjs` for the tools, `demos/*.test.mjs` for the demos' scripts (`node:test`). |

## Extensions

Featured demos (§20 of the design), each with a README and a 30-second "Try it":

| Id | What it does | Status |
|---|---|---|
| `muon-samples.guardrails` | Blocks `rm -rf /`, force-pushes to main, `curl … \| sh`, dropping databases, and writes to `.env*` and key files | works (`PreToolUse` hooks) |
| `muon-samples.format-on-edit` | Runs prettier, rustfmt, ruff or gofmt on each file an agent edits, and tells the agent | works (`PostToolUse` hook) |
| `muon-samples.test-gate` | Runs the project's tests when an agent tries to stop; failures keep it working, up to N times | works (`Stop` hook) |
| `muon-samples.session-notes` | Writes `.muon/notes/<date>-<thread>.md` at the end of each turn and gives new threads the latest notes | works (`Stop` and `SessionStart` hooks, a prompt command) |
| `muon-samples.local-models` | Ollama and LM Studio as providers, with their URLs as settings, and a panel of pulled models with "Pull model" | works (panel needs Ollama) |
| `muon-samples.mika` | Mika, a demo external agent: a colleague at a fictional company, reached over A2A at `localhost:4747` | works (needs `pnpm mika` running and an Anthropic key) |
| `muon-samples.claude-code-plugin` | A real Claude Code plugin folder (skill, commands, hooks, `.mcp.json`) | installs through "Install from folder" |
| `muon-samples.release-kit` | A skill pack made with `pack.mjs --skills`: `/bump-version` (only you start it), `/changelog-entry` and `/pr-description`; two bundle scripts, so installing mentions them | works |

Web research, PR helper and Cost guard started here and are now built into Muon, as `muon.web-research`, `muon.pr-helper` and `muon.cost-guard` in [`src-tauri/resources/extensions/`](../../src-tauri/resources/extensions/). Their tests stay in `test/demos/` and read them from there. A copy of the old `muon-samples.*` version that someone installed is turned off as superseded, with a hint to uninstall it.

Small fixtures (§11) that exercise one contribution point each: `paper-theme` (1.0.0 and 1.1.0, for updates), `review-skills`, `fetch`, `git-commands`, `prompt-macros`, `plain-writing`, `stack-presets` and `extra-previews`. `fetch` runs the same server as the built-in Web research, so an installed copy shows as superseded. `token-meter` belongs to the code tier and isn't here yet.

## Skill packs

A skill pack is an extension with only `contributes.skills`. Make one from a folder of skill folders, each with a `SKILL.md` (directly, or under `skills/` as in a Claude Code plugin):

```sh
node tools/mock-marketplace/pack.mjs --skills ./my-skills --id acme.team-skills --out <marketplace root>
node tools/marketplace/cli.mjs publish --skills ./my-skills --id acme.team-skills   # or publish it to the local marketplace
```

It writes `my-skills/muon-extension.json` (category `skills`, the skills in folder order) and, unless there is one, a README with a table of the skills. Packing again keeps what you changed in the manifest and updates its skills; `--version`, `--name`, `--description` and `--publisher` set those fields. Each `SKILL.md` needs a `name` and a `description`, and two skills can't share a name. The version's index entry lists the skills (`skills`, protocol 1.2), so Muon shows them before an install. See [`docs/skills.md`](../../docs/skills.md).

## Hook scripts and settings

Hook commands find their scripts through `"$MUON_EXTENSION_PATH"`, and settings reach them as environment variables, `"$MUON_SETTING_<KEY>"` (camelCase split, other characters `_`), for example `node "$MUON_EXTENSION_PATH/hooks/gate.mjs" --max-attempts "$MUON_SETTING_TEST_GATE_MAX_ATTEMPTS"`. Muon never substitutes `${setting:…}` into a command line, because a value would then run as shell; keep the double quotes so a value stays one argument. Each script treats an empty value as its default. Scripts read the hook input as JSON on stdin. Exit 0 means proceed, with optional camelCase output on stdout; exit 2 blocks, with the reason on stderr.

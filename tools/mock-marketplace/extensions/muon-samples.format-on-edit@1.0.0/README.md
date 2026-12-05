# Format on edit

After every agent `edit_file` or `write_file`, runs your project's formatter on that file. When the formatter changes something, the agent is told, so its next edit matches the file on disk.

## Try it (30 seconds)

1. Install **Format on edit** from the Extensions tab.
2. Open a Rust project (any folder with a `Cargo.toml`) and ask an agent: "Add a function `fn  add( a:i32,b:i32)->i32{a+b}` to src/lib.rs, exactly as written."
3. The file on disk ends up as `fn add(a: i32, b: i32) -> i32 {` …, and the transcript shows a hook line: "rustfmt reformatted src/lib.rs after your edit."

## Which formatter runs

| Files | Formatter | When |
|---|---|---|
| `.js .ts .tsx .jsx .mjs .cjs .json .css .scss .less .html .vue .svelte .md .mdx .yaml .yml .graphql` | `prettier --write` | The project uses prettier: a `.prettierrc*` or `prettier.config.*` file, or `prettier` in `package.json`, in the file's folder or a parent up to the worktree. The project's `node_modules/.bin/prettier` is preferred over one on `PATH`. |
| `.rs` | `rustfmt --edition <edition>` | A `Cargo.toml` above the file. The edition comes from the nearest `Cargo.toml` that sets one (default 2021). Only the edited file is formatted, not the whole crate. |
| `.py` | `ruff format` | `ruff` is in `.venv/bin` or on `PATH`. |
| `.go` | `gofmt -w` | `gofmt` is on `PATH`. |

Anything else, or a formatter that isn't installed, is skipped silently. A formatter that fails (say, on a syntax error the agent is about to fix) is skipped with a note in the hook log.

## Settings

| Key | Default | |
|---|---|---|
| `formatOnEdit.enabled` | `true` | Turn formatting off without disabling the extension. |

## How it works

A `PostToolUse` command hook (matcher `edit_file|write_file`) runs `hooks/format.mjs` with the hook input on stdin. It hashes the file, runs the formatter, hashes again, and prints `{"additionalContext": "…"}` when the hash changed. It never blocks a tool call.

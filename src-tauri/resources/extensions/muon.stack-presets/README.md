# Stack presets

Permission presets for Node, Rust and Python projects. A preset lets agents run the usual install, test, lint and build commands in a project without asking each time.

| Preset | For projects with | Commands that run without asking |
|---|---|---|
| pnpm project | `pnpm-lock.yaml` | `pnpm install`, `pnpm test *`, `pnpm lint *`, `pnpm build`, `pnpm run *` |
| npm project | `package-lock.json` | `npm install`, `npm test *`, `npm run *` |
| Rust project | `Cargo.toml` | `cargo build *`, `cargo test *`, `cargo clippy *`, `cargo fmt *`, `cargo check *` |
| Python project | `pyproject.toml` | `uv sync`, `pytest *`, `ruff check *`, `ruff format *` |

In a pattern, `*` matches any arguments.

## Apply a preset

1. Open the project.
2. Open Extensions → Stack presets → Contributions.
3. Click **Apply to project** next to the preset.

Muon adds the commands to the permission rules of the project. Your other rules stay as they are. If you apply the same preset again, nothing changes. These presets do not change the rules for file edits.

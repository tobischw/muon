# Stack presets

"Always allow" rules for common stacks, so agents in Ask or Auto-edit mode don't stop to ask before running tests and builds:

- **Node (pnpm and npm)**: `pnpm test *`, `pnpm lint *`, `pnpm build *`, `pnpm typecheck *`, `npm test *`
- **Rust (cargo)**: `cargo test *`, `cargo check *`, `cargo clippy *`, `cargo fmt *`, `cargo build *`
- **Python (uv and pytest)**: `pytest *`, `ruff *`, `uv sync *`, and exactly `uv run pytest` (`uv run` can run anything, so only the exact command is allowed)

Presets are never applied by themselves. Rules never match commands that chain or redirect.

## Try it

1. Install **Stack presets** and open a project with a `Cargo.toml`, `pnpm-lock.yaml` or `pyproject.toml`.
2. The project overview suggests the matching preset. Click **Apply** (or use "Apply to project…" on the extension page).
3. Set a thread to Ask and ask it to run the tests: it runs them without a permission prompt.

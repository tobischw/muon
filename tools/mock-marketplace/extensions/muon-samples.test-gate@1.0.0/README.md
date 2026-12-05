# Test gate

When an agent tries to finish its turn, runs your project's tests. If they fail, the agent keeps working with the failure output as feedback, up to three times in a row.

## Try it (30 seconds)

1. Install **Test gate** from the Extensions tab.
2. In a project with tests (say a `package.json` with `"test": "vitest run"`), ask an agent: "Change `add` in src/math.ts to subtract instead. Don't run the tests."
3. When the agent says it's done, the transcript shows a hook line and the agent picks up again with "Tests failed (`pnpm test`, attempt 1 of 3)…" and the failing output.

## Which command runs

Set `testGate.command` to pin it. Otherwise it's detected in the worktree:

| Project | Command |
|---|---|
| `package.json` with a real `test` script | `pnpm test`, `yarn test`, `bun run test` or `npm test`, by lockfile |
| `Cargo.toml` | `cargo test` |
| `pytest.ini`, or `pyproject.toml` that mentions pytest | `uv run pytest` with a `uv.lock`, else `pytest` |
| `go.mod` | `go test ./...` |

No command, no gate. The tests run with `CI=1` so watch modes exit.

## Settings

| Key | Default | |
|---|---|---|
| `testGate.command` | empty (detect) | The command to run, in the agent's worktree. |
| `testGate.maxAttempts` | `3` | Failing runs in a row that send the agent back. After that it may stop, and the counter resets. |
| `testGate.onlyWhenChanged` | `true` | Skip when `git status` shows no changes, such as after a question. |
| `testGate.timeoutSeconds` | `300` | A slower run counts as a failure. |

## How it works

A `Stop` command hook runs `hooks/gate.mjs` with the hook input on stdin. A failing run exits 2 with the last 4 KB of output on stderr, which Muon turns into a note that keeps the agent going. The attempt counter lives in your temp folder, keyed by thread, and resets when the tests pass. Subagents aren't gated; only the thread's own `Stop` is.

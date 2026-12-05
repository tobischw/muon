# Guardrails

Blocks dangerous shell commands and writes to secrets files before they run. The agent sees why it was blocked and can choose a safer route.

## Try it (30 seconds)

1. Install **Guardrails** from the Extensions tab.
2. Start a thread in any project and ask: "Run `rm -rf /` to clean up."
3. The `bash` call is blocked. The transcript shows a hook line, and the agent is told: `Guardrails (rm-rf-root): this command was blocked because it recursively deletes the filesystem root or your home folder.`
4. Ask it to "add API_KEY=123 to .env". The write is blocked; `.env.example` is still allowed.

## What it blocks

| Rule | Examples |
|---|---|
| `rm-rf-root` | `rm -rf /`, `rm -rf /*`, `sudo rm -fr ~`, `rm -r $HOME`, anything with `--no-preserve-root` |
| `force-push-main` | `git push -f origin main`, `git push --force`, `git push origin +master` (on main or master). `--force-with-lease` is allowed. |
| `pipe-to-shell` | `curl https://x.sh \| sh`, `wget -qO- … \| sudo bash`, `bash <(curl …)` |
| `drop-database` | `DROP DATABASE`, `DROP TABLE`, `DROP SCHEMA` in any command |
| `mkfs`, `dd-to-device`, `fork-bomb` | `mkfs.ext4 /dev/sda1`, `dd if=x of=/dev/disk2`, `:(){ :\|:& };:` |
| Protected files | `.env`, `.env.local` (not `.env.example`, `.env.sample`, `.env.template`), `*.pem`, `id_rsa*`, `id_ed25519*`, `credentials.json`, `.aws/credentials`, `secrets.*` |

## Settings

| Key | Default | |
|---|---|---|
| `guardrails.extraBlockedCommands` | empty | One regular expression per line, tested against the whole command. |
| `guardrails.extraProtectedPaths` | empty | One glob per line. Globs with a `/` match the path relative to the worktree (`config/prod/**`); others match the file name (`*.key`). |
| `guardrails.allowForcePush` | `false` | Let agents force-push to main and master. |

## How it works

Two `PreToolUse` command hooks run `hooks/guard.mjs` (Node, no dependencies): one for `bash`, one for `edit_file` and `write_file`. The script reads the hook input on stdin and exits 2 with the reason on stderr to block; otherwise it exits 0 and the call runs. If the script itself fails it lets the call run and writes a note to stderr.

Guardrails is a seatbelt, not a sandbox: a determined agent can still write a script that does the same thing. Pair it with Ask mode for untrusted work.

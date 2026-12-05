# Guardrails

Blocks destructive shell commands and writes to secrets files before they run. The agent is told why and can take a safer route. The transcript shows a hook line each time.

It's on by default and only catches what is almost never intended:

| Rule | Examples |
|---|---|
| `rm-rf-root` | `rm -rf /`, `rm -rf /*`, `sudo rm -fr ~`, `rm -r $HOME`, anything with `--no-preserve-root` |
| `force-push-main` | `git push -f origin main`, `git push --force` on main or master, `git push origin +master`. `--force-with-lease` is allowed. |
| `mkfs`, `dd-to-device`, `fork-bomb` | `mkfs.ext4 /dev/sda1`, `dd if=x of=/dev/disk2`, `:(){ :\|:& };:` |
| Protected files | `.env`, `.env.local` (not `.env.example`, `.env.sample`, `.env.template`), `*.pem`, `id_rsa*`, `id_ed25519*`, `credentials.json`, `.aws/credentials`, `secrets.*` |

## Settings

| Key | Default | |
|---|---|---|
| `guardrails.strict` | `false` | Also block piping a download into a shell (`curl … \| sh`, `bash <(curl …)`) and `DROP DATABASE`, `DROP SCHEMA` or `DROP TABLE` in any command. |
| `guardrails.extraBlockedCommands` | empty | One regular expression per line, tested against the whole command. |
| `guardrails.extraProtectedPaths` | empty | One glob per line. Globs with a `/` match the path relative to the worktree (`config/prod/**`); others match the file name (`*.key`). |
| `guardrails.allowForcePush` | `false` | Let agents force-push to main and master. |

## How it works

Two `PreToolUse` command hooks run `hooks/guard.mjs` with Node: one for `bash`, one for `edit_file` and `write_file`. The script reads the hook input on stdin and exits 2 with the reason on stderr to block; otherwise it exits 0 and the call runs. Without Node on your PATH, Muon downloads its own copy.

If the hooks can't run, Muon shows a notice at the top of the window, and the hooks' `failClosed` patterns block the commands and files in the table above until they can (any force push and any `.env*` file, to be safe). Everything else runs unchecked. `guardrails.strict` and the extra commands and paths need the hooks to run.

Guardrails is a seatbelt, not a sandbox: an agent can still write a script that does the same thing. Use Ask mode for work you don't trust.

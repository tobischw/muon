# Keys from a command

A provider's key doesn't have to be pasted into Settings. It can come from a command that prints it: your password manager, a vault, or a script your company gives you that trades your sign-in for a short-lived token. Muon runs the command when it needs a key, keeps the key in memory for a while, and runs the command again when the key expires or the provider refuses it.

If you used Claude Code's `apiKeyHelper`, this is the same idea, and your script works unchanged.

## Setting one up

In **Settings → Providers**, click **Key from a command…** under a provider, type the command, and click **Test**. Muon runs it once and shows `Got a key (sk-…abcd)`, or what went wrong. Click **Save** to use it. The provider then shows **From a command**, and the command is used instead of any saved key.

The command must print only the key. Anything else on its output, like a welcome banner, is an error.

Commands are saved in `~/.muon/settings.json`. Anthropic's is `auth.command`, named after Claude Code's setting; every other provider's goes in `auth.commands`, by provider id:

```json
{
  "auth.command": "op read op://Work/Anthropic/credential",
  "auth.commands": {
    "openai": "security find-generic-password -s openai-api-key -w"
  }
}
```

The key itself is never written anywhere: not to `settings.json`, not to `~/.muon/config.json`, and not to logs.

## Examples

**1Password**, with its CLI signed in:

```sh
op read "op://Work/Anthropic API/credential"
```

**macOS Keychain**, after saving the key once with `security add-generic-password -a "$USER" -s anthropic-api-key -w`:

```sh
security find-generic-password -s anthropic-api-key -w
```

**HashiCorp Vault**:

```sh
vault kv get -field=api_key secret/llm/anthropic
```

**A company sign-in.** A script that exchanges your SSO session for a short-lived key. `MUON_PROVIDER` tells it which provider is asking, so one script can serve all of them:

```sh
#!/bin/sh
# ~/bin/llm-token: prints a key for $MUON_PROVIDER that's good for an hour.
exec curl -sf -H "Authorization: Bearer $(acme-sso token)" \
  "https://llm-gateway.acme.dev/keys/$MUON_PROVIDER" | jq -r .key
```

Then set `~/bin/llm-token` as the command for each provider.

## When it runs

- When a provider first needs a key, and again once the key is older than **Run key commands again after** (five minutes by default; `0` runs it for every request).
- Right away when the provider answers 401 or 403, after which the request is sent once more with the new key.
- Once at a time per provider: requests that need a key while it runs wait for that run.

The command runs in `/bin/sh` from your home folder, with the PATH of your login shell, and has 30 seconds to finish. Your other provider keys aren't in its environment.

If it fails, the thread says so, naming the command and how it ended (its exit code, or that it timed out or printed nothing). What it printed is never shown, so run the command in a terminal to see why.

## Who can set one

A command runs code on your Mac, so only you and your organization can set one. A project's files, a repository (including a `.claude/settings.json` with `apiKeyHelper`), an extension and a shared project's host never can.

## For a company

IT can set the command for everyone in [managed settings](/docs/multiplayer/teams), and lock it so it can't be changed:

```json
{
  "settings": {
    "auth.command": "/usr/local/bin/acme-llm-token anthropic",
    "auth.commands": { "openai": "/usr/local/bin/acme-llm-token openai" },
    "auth.commandTtlSeconds": 900
  },
  "lock": ["auth.command", "auth.commands"]
}
```

Settings then shows the command with **Set by your organization**. People can test it, but not change or remove it. Without the lock it's only a default, which a person's own setting replaces.

The full details are in [providers.md](https://github.com/tobischw/muon/blob/main/docs/providers.md#keys-from-a-command).

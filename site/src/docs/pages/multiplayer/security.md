# Security model

Sharing a project lets other people's agents work on the host, and trusts the host with what members send.

- **The host can read everything in the project:** every message, transcript, file and diff. Join only people you'd trust with what you send. The host isn't trusted with your computer, though: your Muon checks what it sends, never uses its names as file paths, and never runs anything it names. When your turns use your key, the host builds what your model reads, so it could try to steer your model, but it never gets the key.
- **Members can do only what their role allows,** checked on the host for every command and every tool call their turns make.
- **Relays and networks can read nothing.** Sessions are encrypted end to end.
- **Keys never travel.** Your provider key stays in your Muon, and the host's stay on the host.

## What protects the host

- **Commands wait for an approver** once someone besides the owner writes in a thread. Network tools count as risky.
- **Secrets are held back.** Members never get the host's keys, tokens or settings. Files that look like secrets (`.env`, `*.pem`, SSH keys) are refused below Admin, and text that matches a known secret is sent as `[redacted]`.
- **Only the owner** opens a terminal on the host.
- **Spending is bounded,** by each person's own key or a daily budget.
- **Messages are fenced.** The model sees who wrote what, in headers people can't fake, and text never counts as an approval.
- **Invites are signed,** so their role, project and expiry can't be changed. Nobody gets in until you compare a six-digit code, so a leaked link isn't enough. [Company sign-in](/docs/multiplayer/sso) replaces the code only for servers whose key a team extension pins.

## Who can read what

Connections use `wss://` or Tailscale. Inside, Muon runs its own encrypted session (Noise) between each device and the host, checked against the host's key from the invite.

| | The network | A relay | The host | Other members |
|---|---|---|---|---|
| Messages, transcripts, files, diffs, presence | No | No | Yes | In projects they're in |
| The host's provider keys and secrets | No | No | Yes | No |
| Your provider key | No | No | No | No |
| Who is connecting | No | Host ids and IP addresses | Yes | Presence only |
| That a connection exists, its size and timing | Yes | Yes | Yes | No |

The worst a relay can do is drop or delay traffic. Removing someone stops what they see from then on, but can't erase what's on their screen.

The full threat model is in [protocol.md §10](https://github.com/tobischw/muon/blob/main/docs/multiplayer/protocol.md#10-security).

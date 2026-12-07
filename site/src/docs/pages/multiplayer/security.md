# Security model

Sharing a project lets other people's agents work on the host, and trusts the host with what members send.

- **The host can read everything in the project.** Join only people you'd trust with what you send. The host isn't trusted with your computer, though: your Muon checks what it sends and never runs anything it names. When your turns use your key, the host builds what your model reads, so it could try to steer your model, but it never gets the key.
- **Members can do only what their role allows,** checked on the host for every command and tool call.
- **Relays and networks can read nothing.** Sessions are encrypted end to end.
- **Keys never travel.** Your provider key stays in your Muon, and the host's stay on the host.

## What protects the host

- **Commands wait for an approver** once someone besides the owner writes in a thread. Network tools count as risky.
- **Secrets are held back.** Members never get the host's keys, tokens or settings. Files that look like secrets (`.env`, `*.pem`, SSH keys) are refused below Admin, and text that matches a known secret is sent as `[redacted]`.
- **Only the owner** opens a terminal on the host, or Admins on a sandboxed server that allows it. A terminal is its opener's: nobody else sees it.
- **Messages are fenced.** The model sees who wrote what, in headers people can't fake, and text never counts as an approval.
- **Invites are signed,** so their terms can't be changed, and nobody gets in until you compare a six-digit code. [Company sign-in](/docs/multiplayer/sso) replaces the code only for servers whose key a team extension pins.

## Who can read what

Over `wss://`, Tailscale or the same network, Muon runs its own encrypted session (Noise) between each device and the host, checked against the host's key from the invite. On the same network the connection around it is plain, so others on it can see that two Macs are talking, and how much, but not what they say. Across the internet Muon always uses `wss://`, Tailscale or a relay.

While you share, your Mac also listens on its local network address. Anyone on that network can open a connection, but without an invite they get no further than the encrypted handshake. Each address may hold only four connections that aren't let in yet, each for a minute unless it redeems an invite, and its attempts are rate limited. Turn off **Settings → Multiplayer → Same network** on networks you don't trust.

| | The network | A relay | The host | Other members |
|---|---|---|---|---|
| Messages, transcripts, files, diffs, presence | No | No | Yes | In projects they're in |
| The host's provider keys and secrets | No | No | Yes | No |
| Your provider key | No | No | No | No |
| Who is connecting | No | Host ids and IP addresses | Yes | Presence only |
| That a connection exists, its size and timing | Yes | Yes | Yes | No |

The worst a relay can do is drop or delay traffic. Removing someone stops what they see from then on, but can't erase what's on their screen.

The full threat model is in [protocol.md §10](https://github.com/tobischw/muon/blob/main/docs/multiplayer/protocol.md#10-security).

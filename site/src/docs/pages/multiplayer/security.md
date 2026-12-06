# Security model

Sharing a project means letting other people's agents work on your computer, and trusting someone else's computer with what you send. This page says plainly what each party can and can't do.

## The short version

- **The host can read everything in the project**, because it runs the tools and builds what the model reads. Only join projects of people you'd trust with what you send there.
- **Members can do what their role allows,** checked on the host for every action. Nothing more.
- **Relays and networks can read nothing.** Sessions are encrypted end to end between each person's Muon and the host.
- **Keys never travel.** Your provider key stays in your Muon. The host's keys stay on the host.

## The host

The host is trusted with the project. It sees every message, transcript, file and diff in it.

It's not trusted with your computer. Your Muon treats everything from a host as untrusted: it checks every id and size, never uses names from the host as file paths, doesn't show the host's extension panels, and never runs anything the host names. In a project where your turns use your account, the host builds what your model reads, so it could try to steer your model, but it never gets your key and can't run anything on your Mac.

## Members

On the host, a member can only do what their [role](/docs/multiplayer/roles) allows. Their Muon can't get around that, because every command, and every tool call their turns send, is checked again on the host, as if it came from an untrusting model.

- **Commands wait for an approver** once someone other than the owner has written in a thread, and network tools count as risky.
- **Secrets are held back.** Members never get the host's keys, tokens or settings. Files that look like secrets (`.env`, `*.pem`, SSH keys and the like) are refused to anyone below Admin. Text that matches a known secret is replaced with `[redacted]` before it's sent to members.
- **No terminal.** Only the owner can open a shell on the host.
- **Spending is bounded.** In their own-account mode, they pay for their turns. On the host's keys, a daily budget applies.
- **Messages are fenced.** The model sees who wrote what, in host-written headers people can't fake, and text is never taken as an approval.
- **Removing someone** stops their running turns at once.

## Relays and networks

Connections use `wss://`, except to the same machine or over Tailscale, which encrypts on its own. Inside, Muon runs its own encrypted session (Noise) between each person's device and the host, checked against the host's key from the invite. A relay, a proxy or anyone on the network sees only that a connection exists, its size and timing. See [what a relay can see](/docs/multiplayer/relays#what-a-relay-can-and-cant-see).

## Invites

- An invite is signed by the host, so its role, project and expiry can't be changed.
- It expires (after a day by default) and can be revoked.
- Nobody gets in without you comparing a six-digit code and choosing **Let in**, so a leaked link alone isn't enough.

## Who can read what

| | The network | A relay | The host | Other members |
|---|---|---|---|---|
| Messages, transcripts, files, diffs | No | No | Yes | Yes, in projects they're in |
| Presence | No | No | Yes | Yes, in projects they're in |
| The host's provider keys and secrets | No | No | Yes | No |
| Your provider key | No | No | No | No |
| Who is connecting | No | Host id only | Yes | Presence only |
| That a connection exists, its size and timing | Yes | Yes | Yes | No |

People keep what they've already seen. Removing someone stops what they can see from then on, but can't erase what's on their screen.

The full threat model is in [protocol.md §10](https://github.com/tobischw/muon/blob/main/docs/multiplayer/protocol.md#10-security).

# Chamber, the protocol

Shared projects run on Chamber, an open protocol for several people working in one project with the same coding agents. It's written so that someone outside Muon could build a host or a client from it. Muon implements version 0.1.

The name comes from the cloud chamber, where you watch particles' tracks as they happen. Here you watch agents work, together.

## The pieces

- **Hosts and members.** One machine, the host, keeps the project and runs every tool. Members connect from their own client.
- **Identity.** Hosts and devices each have an Ed25519 key. A host's id is derived from its key, so a client can check it's talking to the host it was invited to.
- **Invites.** Signed by the host, carrying the role, the project, an expiry and the host's addresses. Redeeming one puts the person in a waiting room until the host admits them after comparing a six-digit code.
- **Transport.** A WebSocket (`wss://`) carrying a Noise XX session, so the session is end to end encrypted whether it goes direct, through a proxy or through a relay.
- **Authorization.** Six roles, from viewer to owner, checked on the host for every command and every tool call.
- **One history.** The host's log decides the order of everything, so everyone sees the same thing.
- **Two ways to run turns.** In `members` mode, each person's client calls the model with their own key and sends tool calls to the host. In `host` mode, the host calls the model, under budgets.
- **Presence.** Who's here, where they are and who's typing, and nothing more.
- **Relays.** A small service that joins connections for hosts that can't accept them, and can't read them.

## What Chamber promises

1. Everyone sees the same history, in the same order.
2. Every human action is attributed, by the host, from the authenticated session.
3. Every command is authorized against the member's role, on the host.
4. Only the host can read the traffic. Relays and networks in between can't read, change or replay it.
5. Secrets stay where they are. Provider keys never cross the wire.
6. No account pays for a turn its owner didn't run, confirm or opt into.

## Read the spec

The full specification, with the wire format, every message and the security tests an implementation should pass, is [protocol.md on GitHub](https://github.com/tobischw/muon/blob/main/docs/multiplayer/protocol.md). The experience it's built for is in [ux.md](https://github.com/tobischw/muon/blob/main/docs/multiplayer/ux.md), and the build order in [plan.md](https://github.com/tobischw/muon/blob/main/docs/multiplayer/plan.md).

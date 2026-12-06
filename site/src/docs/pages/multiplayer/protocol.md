# Chamber, the protocol

Shared projects run on Chamber, an open protocol for several people working in one project with the same coding agents, written so that others could build a host or a client from it. Muon implements version 0.1. The name comes from the cloud chamber, where you watch particles' tracks as they happen.

In Chamber, one host keeps the project and runs every tool, and members connect from their own client. Hosts and devices each have an Ed25519 key. Sessions are Noise XX inside a WebSocket, end to end encrypted, direct or through a relay. Turns run in `members` mode, where each client calls the model with its own key and sends tool calls to the host, or in `host` mode, where the host calls the model under budgets.

## What it promises

1. Everyone sees the same history, in the same order.
2. The host attributes every human action, from the authenticated session.
3. Every command is checked against the member's role, on the host.
4. Only the host can read the traffic. Nothing in between can read, change or replay it.
5. Provider keys never cross the wire.
6. No account pays for a turn its owner didn't run, confirm or opt into.

The full specification, with the wire format and the security tests an implementation should pass, is [protocol.md](https://github.com/tobischw/muon/blob/main/docs/multiplayer/protocol.md). The experience it's built for is in [ux.md](https://github.com/tobischw/muon/blob/main/docs/multiplayer/ux.md), and the build order in [plan.md](https://github.com/tobischw/muon/blob/main/docs/multiplayer/plan.md).

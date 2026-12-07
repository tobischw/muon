# Known limits

The gaps we know about, and what to do instead. Most are on the [roadmap](/docs/multiplayer/roadmap).

## Reaching and joining

- **Guest Wi-Fi often keeps devices apart,** so the same network may not work at a café or a hotel. Use [Tailscale or a relay](/docs/multiplayer/pair#1-make-sure-they-can-reach-you) there.
- **Someone who joined on the same network keeps that address.** If your Mac's local address changes, they can't reconnect until you send them a new invite. With Tailscale or a relay set up when they joined, they'd have used that instead.
- **Keep awake does nothing yet.** **Settings → Multiplayer → Keep awake while shared** has no effect, so keep your Mac awake yourself while people work.
- **Join lists only a team's servers,** the ones a [team extension](/docs/multiplayer/teams) names, not projects on other people's Macs.
- **Team invites come only from runners** (`muon-runner team-invite`). A Mac can't invite people to itself, only to a project.

## Turns and agents

- **No subagents** in turns that run in a member's Muon. The agent does the work itself.
- **Approvals are bare.** Requests don't name who can approve or say who answered, and they aren't routed to approvers.
- **No hint when steering someone else's turn.** A message sent while Ana's turn runs reaches it at its next step, on her account, without saying so.
- **Budgets reset when the host restarts.**

## Managing a shared project

- **Whose keys pay, the floor, the budget,** and whether approvers may allow their own turns are fixed at the first share. To choose again, stop sharing and share again; members are kept.
- **No usage or activity view** in the Multiplayer panel, and no way there to revoke one of a member's devices. On a runner, `muon-runner revoke-device` does it.
- **No comments or mentions yet,** so Commenters differ from Viewers only in suggesting layouts. People can't edit files; only agents can.

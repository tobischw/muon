# Known limits

Multiplayer is experimental. These are the gaps we know about today, and what to do instead.

## Joining and reaching

- **No local network without Tailscale.** Your Mac's listener doesn't serve TLS, and Muon won't send a session over plain Wi-Fi. Use [Tailscale](/docs/multiplayer/reaching#tailscale) or a [relay](/docs/multiplayer/relays), even in the same room.
- **No notification for join requests.** They show only in the sidebar's **Wants to join** section, and lapse after 15 minutes.
- **Keep awake does nothing yet.** **Settings → Multiplayer → Keep awake while shared** has no effect, so a sleeping Mac goes offline for everyone. Keep it awake yourself while people work.
- **Join lists only a team's servers.** Projects listed for the team show in Join only on servers a [team extension](/docs/multiplayer/teams) names. There's no list of projects on other people's Macs.
- **Team invites come only from runners.** `muon-runner team-invite` makes one; a Mac can't yet invite people to itself rather than to a project.

## Turns and agents

- **No subagents in turns that run in a member's Muon.** The agent does the work itself. Turns on the host use subagents as usual.
- **Approvals are bare.** The request doesn't name who can approve, the answer doesn't say who gave it, and requests aren't routed to approvers in particular: everyone sees the thread under Waiting on you.
- **No hint when steering someone else's turn.** A message sent while Ana's turn runs reaches her turn at its next step, on her account, without saying so.
- **Budgets reset when the host restarts.** Spending on the host's keys is counted in memory.

## Managing a shared project

- **Whose keys pay can't be changed after the first share,** and neither can the floor, the budget, or whether approvers may allow their own turns. Settings in Settings → Multiplayer apply to projects shared afterwards.
- **No unsharing.** To stop sharing, remove each member and revoke open invites from the Multiplayer panel.
- **No usage or activity view** in the Multiplayer panel, and no way there to revoke one device of a member. On a runner, `muon-runner revoke-device` does it.
- **Commenter is the same as Viewer,** since comments aren't built.
- **No mentions of people,** and no editing of files by people, only by agents.

Most of these are on the [roadmap](/docs/multiplayer/roadmap).

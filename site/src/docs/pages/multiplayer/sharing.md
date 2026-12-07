# Sharing a project

The Share dialog and what follows it. For a walkthrough, see [Pair with a friend](/docs/multiplayer/pair) or [A small team](/docs/multiplayer/small-team).

Open it from the project tab's menu (**Share…**, or **Invite…** once shared) or the **Multiplayer** panel. It isn't offered if your organization keeps sharing off with [managed settings](/docs/multiplayer/teams#managed-settings).

## The dialog

Enter a **Name** for the person, pick a [preset](#presets) or click **Adjust**, then **Copy link**, or **Show code** for a code to read out loud. The buttons wait until you pick, so you always see the terms. Anyone with the link can ask to join, but only you let them in.

The first time, the dialog also checks [who can reach this Mac](#who-can-reach-this-mac), and says that everyone you invite sees every thread, but not your other projects, keys or settings.

## Presets

Muon ships four, in the built-in **Sharing presets** extension. A [team extension](/docs/multiplayer/teams) can add its own, listed first.

| Preset | Role | Turns use | Invite | Waits for approval |
|---|---|---|---|---|
| Pair with someone | Collaborator | Their own keys | 1 day, 1 person | Commands |
| Small team | Collaborator | Their own keys | 7 days, up to 10 people | As in Settings |
| Review only | Commenter | Their own keys | 7 days, up to 10 people | As in Settings |
| Demo or class | Collaborator | This Mac's keys, $2 a day each | 1 hour, up to 30 people | Edits and commands |

**Adjust** shows the same fields to change: the [role](/docs/multiplayer/roles), when the invite expires (1 hour to 30 days), how many people may use it (1 to 100), [whose keys pay](/docs/multiplayer/keys) with a daily budget, and [what waits for approval](/docs/multiplayer/turns#approvals). The last two are fixed at the first share; to change them, stop sharing and share again.

## Who can reach this Mac

Before a project's first share, Muon checks how others could reach your Mac, trying each relay for real. It says the result in one line, like "Only people on your tailnet can reach this Mac, through Tailscale.", with at most one fix: **Set up a relay** or **Install Tailscale**. Once shared, the dialog shows **Reachable through** instead, like "Tailscale (100.101.1.2), Same network (192.168.1.20)". See [the ways in](/docs/multiplayer/pair#1-make-sure-they-can-reach-you).

## Letting people in

A request shows as a toast, in the sidebar and the **Multiplayer** panel, and as a notification while Muon is in the background: "Ana wants to join shop-app as Collaborator", with a six-digit code. Click **Let in** only if Ana reads you the same code. Two people on one link show different codes, which is how a forwarded link gets caught. Requests lapse after 15 minutes.

## Once it's shared

- The **Multiplayer** panel lists members and open invites, with **Revoke** for each invite.
- **Listed for the team**, in the Share dialog, shows the project in Join to people who are already members of this computer. See [Teams and managed settings](/docs/multiplayer/teams#your-teams-servers-in-join).
- Nobody's layout changes. Commenters and up can **Suggest to everyone** a layout they applied. See [Layouts](/docs/workspace/layouts#in-a-shared-project).
- Everyone sees the project context and shared memory in the Project panel, and admins can edit them. Agents use shared memory only: your private memory waits until you stop sharing. See [Project memory](/docs/agents/memory).

## Disconnect, remove or stop sharing

Hover someone's avatar in the title bar, or find them in the **Multiplayer** panel. The owner, and admins for people below Admin, get:

- **Disconnect**: closes their connection now. They stay a member and can **Reconnect**.
- **Remove from project**: after a confirmation, stops their running turns, withdraws their queued messages and closes their connection for good. Their messages stay, under "Ana (removed)".

**Stop sharing…**, beside **Share** in the title bar, in the project tab's menu, or at the bottom of the **Multiplayer** panel, disconnects everyone after a confirmation, pauses turns on their accounts and revokes open invites. Members are kept, so sharing again brings them back with their roles. Once nothing on your Mac is shared, it stops listening and leaves its relays.

## From a runner

A [runner](/docs/remote/runners) shares the same way from Muon, or with `muon-runner invite`, `members` and `admit` on its command line. Whose keys pay comes from its [profile](/docs/remote/runners#profiles).

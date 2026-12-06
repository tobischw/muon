# Sharing a project

You share a project from your Mac by creating an invite. Whoever uses it waits until you let them in, after comparing a code, so a forwarded link can't let a stranger in.

## Before you start

- There's nothing to turn on. Sharing turns on **Settings → Multiplayer → Shared projects** by itself, the first time.
- Others need a way to reach your Mac: [Tailscale](/docs/multiplayer/reaching#tailscale), or a [relay](/docs/multiplayer/relays). The Share dialog checks this for you.

If your organization keeps shared projects off with [managed settings](/docs/multiplayer/teams#managed-settings), Share isn't offered.

## Create an invite

1. Right-click the project's tab and choose **Share…**, or click **Share…** in the **Multiplayer** panel.
2. The first time, the dialog opens with a line on [who can reach this Mac](#who-can-reach-this-mac).
3. Enter a **Name**: what to call the person, like "Ana". It's how they show up everywhere.
4. Pick a [preset](#presets), or click **Adjust** to set each field yourself.
5. Click **Copy link**, or **Show code** to read a code like `7KQ4-XM2P-9DRT-Q3VB` out loud, with the address beneath it.

Nothing is picked when the dialog opens, and the buttons wait until you pick a preset or click **Adjust**, so you always see the terms you share on.

Send the link privately: anyone who has it can ask to join, though only you can let them in.

The first time you share a project, the dialog says what that means:

> Everyone you invite sees every thread in the project, including what agents ran and printed. They can't see your other projects, your keys or your settings. Their turns use their own keys. Commands they ask for run on this Mac and wait for an approver.

## Presets

A preset fills in the whole dialog in one pick. Muon ships four, in the built-in **Sharing presets** extension:

| Preset | Role | Turns use | Invite | Waits for approval |
|---|---|---|---|---|
| Pair with someone | Collaborator | Their own keys | 1 day, 1 person | Commands |
| Small team | Collaborator | Their own keys | 7 days, up to 10 people | As in Settings |
| Review only | Commenter | Their own keys | 7 days, up to 10 people | As in Settings |
| Demo or class | Collaborator | This Mac's keys, $2 a day each | 1 hour, up to 30 people | Edits and commands |

A [team extension](/docs/multiplayer/teams) can add its own, listed first. Turn **Sharing presets** off in Extensions and the dialog shows its fields straight away.

**Adjust** shows the fields, filled in from the preset:

- **Role**: starts at **Viewer**, the least access. Each role says in one line what it allows. See [Roles](/docs/multiplayer/roles).
- **Expires**: 1 hour, 1 day, 7 days or 30 days.
- **For**: 1 person, or up to 5, 10, 20, 30, 50 or 100 people.
- **Turns use**: **Each person's own account** or **This Mac's keys**. See [Whose keys pay](/docs/multiplayer/keys).
- **Daily budget**, with this Mac's keys: per person, per day.
- **Waits for approval**: **Commands**, or **Edits and commands**. See [Turns](/docs/multiplayer/turns#approvals).

The last three are set the first time a project is shared. After that it keeps them, and invites only choose the role, expiry and number of people.

## Who can reach this Mac

Before a project's first share, Muon checks how others could reach your Mac. It tries each relay for real, and says the result in a line, with at most one fix:

| The dialog says | Fix offered |
|---|---|
| People on other networks can reach this Mac through relay.example.org. | |
| relay.example.org didn't answer. | **Set up a relay** |
| Only people on your tailnet can reach this Mac, through Tailscale. | **Set up a relay** |
| Only people on this Mac's network can reach it. | **Install Tailscale** |
| Nobody on another computer can reach this Mac yet. | **Install Tailscale** |

The check never holds up sharing. Once a project is shared, the dialog shows **Reachable through** instead, like "Tailscale (100.101.1.2)" or "Relay (relay.example.org)", or "Not reachable from other networks yet" with **Set up**.

## Let them in

When someone uses the invite, a **Wants to join** section appears at the top of your sidebar: "Ana wants to join as Collaborator", with a six-digit code.

1. Ask them to read you the code on their screen.
2. If it matches, click **Let in**. If not, or you don't know who it is, click **Deny**.

If two people wait on one link, both show, with different codes. That's how a forwarded link gets caught. A request lapses after 15 minutes. There's no system notification for it yet, so keep an eye on the sidebar after sending an invite.

## Afterwards

- Invite more people from the same menu, which now reads **Invite…**.
- The **Multiplayer** panel, in the activity bar or the project tab's menu, lists members and open invites, with **Revoke** for each invite, and **Disconnect** and **Remove** for each person. See [Roles](/docs/multiplayer/roles) and [below](#disconnect-remove-or-stop-sharing).
- **Listed for the team**, in the Share dialog of a shared project, lets people who are already members of this computer see the project's name and a one-line description in Join, and ask to join it. See [Teams and organizations](/docs/multiplayer/teams#your-teams-servers-in-join).
- **Settings → Multiplayer** has defaults for newly shared projects: **Permissions with others** and **Daily budget per person**.

## Disconnect, remove or stop sharing

Hover over someone's avatar in the title bar, or find them in the **Multiplayer** panel. The owner, and admins for people below admin, get:

- **Disconnect** closes their connection now. They stay a member and see "Tobi disconnected you." with **Reconnect**, so it's for a pause, not a goodbye. No confirmation.
- **Remove from project** takes them out. After one confirmation, their running turns stop, their queued messages are withdrawn and their connection closes. They see "Tobi removed you from shop-app.", the project leaves their sidebar, and they can't reconnect. Their messages stay, under "Ana (removed)".

To end sharing altogether, choose **Stop sharing…** from the menu beside **Share** in the title bar, the project tab's menu, or the bottom of the **Multiplayer** panel. It asks first, then:

- Everyone in the project is disconnected at once. Turns running on their accounts pause.
- Open invites are revoked.
- Members are kept. Sharing the project again brings them back with their roles, without new invites.
- They see "Tobi stopped sharing shop-app." and the project leaves their sidebar until you share it again.
- Once nothing on your Mac is shared, it stops listening and leaves its relays.

There's no pause: stop sharing and share again instead. Sharing again asks for the terms again, as the first time did.

## Sharing from a runner

A [remote runner](/docs/remote/runners) can host shared projects too, and keeps them available when your Mac is off. Invites come from its command line:

```sh
muon-runner invite --project shop-app --role collaborator --label Ana --expires 1d
muon-runner members        # who's in, and who's waiting, with their codes
muon-runner admit 482913   # or: muon-runner deny 482913
```

Runners always pay for turns with their own keys, under a daily budget per person. To let a whole team pick projects from a runner, see [Teams and organizations](/docs/multiplayer/teams#your-teams-servers-in-join).

## Layouts

Each person arranges their own panels; sharing a project never changes anyone's layout. Agents' layout suggestions reach everyone in the project, and each person applies them or not. To pass on a layout you like, apply it and click **Suggest to everyone**: the others get it as a suggestion, kept in the thread. See [Layouts](/docs/workspace/layouts#in-a-shared-project).

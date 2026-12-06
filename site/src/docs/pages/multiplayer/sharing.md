# Sharing a project

You share a project from your Mac by creating an invite. Whoever uses it waits until you let them in, after comparing a code, so a forwarded link can't let a stranger in.

## Before you start

- **Settings → Multiplayer → Shared projects** is on.
- Others can reach your Mac: it has [Tailscale](/docs/multiplayer/reaching#tailscale), or you've added a [relay](/docs/multiplayer/relays). Without either, the invite only works on this Mac.

## Create an invite

1. Right-click the project's tab and choose **Share…**.
2. Fill in the dialog:
   - **Name**: what to call the person, like "Ana". It's how they show up everywhere.
   - **Role**: starts at **Viewer**, the least access. Each role says in one line what it allows. See [Roles](/docs/multiplayer/roles).
   - **Expires**: 1 hour, 1 day (the default), 7 days or 30 days.
   - **Turns use**, the first time you share: **Each person's own account** (the default) or **This Mac's keys**. See [Whose keys pay](/docs/multiplayer/keys).
3. Check **Reachable through**. It shows how others will connect, like "Tailscale (100.101.1.2)" or "Relay (relay.example.org)". If it says "Not reachable from other networks yet", click **Set up** first.
4. Click **Copy link**, or **Show code** to read a code like `7KQ4-XM2P-9DRT-Q3VB` out loud, with the address beneath it.

Send the link privately: anyone who has it can ask to join, though only you can let them in.

The first time you share a project, the dialog says what that means:

> Everyone you invite sees every thread in the project, including what agents ran and printed. They can't see your other projects, your keys or your settings. Their turns use their own keys. Commands they ask for run on this Mac and wait for an approver.

## Let them in

When someone uses the invite, a **Wants to join** section appears at the top of your sidebar: "Ana wants to join as Collaborator", with a six-digit code.

1. Ask them to read you the code on their screen.
2. If it matches, click **Let in**. If not, or you don't know who it is, click **Deny**.

If two people wait on one link, both show, with different codes. That's how a forwarded link gets caught. A request lapses after 15 minutes. There's no system notification for it yet, so keep an eye on the sidebar after sending an invite.

## Afterwards

- Invite more people from the same menu, which now reads **Invite…**.
- The **People** panel (project tab menu → **People**) lists members and open invites, with **Revoke** for each invite. See [Roles](/docs/multiplayer/roles).
- **Settings → Multiplayer** has defaults for newly shared projects: **Permissions with others** (see [Turns](/docs/multiplayer/turns#approvals)) and **Daily budget per person**.

## Sharing from a runner

A [remote runner](/docs/remote/runners) can host shared projects too, and keeps them available when your Mac is off. Invites come from its command line:

```sh
muon-runner invite --project shop-app --role collaborator --label Ana --expires 1d
muon-runner members        # who's in, and who's waiting, with their codes
muon-runner admit 482913   # or: muon-runner deny 482913
```

Runners always pay for turns with their own keys, under a daily budget per person.

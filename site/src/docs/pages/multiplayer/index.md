# Multiplayer

Shared projects let several people work in one project with the same agents. One Mac keeps the project and runs every tool; the others join from their own Muon, see the threads as they happen, and message the agents.

> Multiplayer is **experimental**. It's off until you turn on **Settings → Multiplayer → Shared projects**, and everyone who shares or joins needs it on. Expect rough edges; [Known limits](/docs/multiplayer/limits) lists the ones we know about.

## How it works

- **The host** is the computer the project lives on: your Mac, or a [remote runner](/docs/remote/runners). Files, commands and tests run there, and only there.
- **Members** join from their own Muon with an invite. They see every thread in the project, and can message agents if their role allows.
- **Your turns use your account.** In a project shared from a Mac, the model is called from the Muon of whoever sent the message, on their own provider key. Commands still run on the host.
- **Everything is attributed.** Once a second person writes in a thread, every message shows who wrote it, and every turn shows whose Muon ran it.
- **The host always shows.** Tabs, thread headers and the composer name the computer agents run on, like "Message the agent on Tobi's Mac".

## Setting up

1. Turn on **Settings → Multiplayer → Shared projects**, on every Mac involved.
2. Make sure the others can reach your Mac: over [Tailscale](/docs/multiplayer/reaching), or through a [relay](/docs/multiplayer/relays) you run.
3. [Share the project](/docs/multiplayer/sharing) and send the invite.
4. The other person [joins](/docs/multiplayer/joining), reads you a six-digit code, and you let them in.

## In this section

| Page | |
|---|---|
| [Roles](/docs/multiplayer/roles) | What each person may do |
| [Whose keys pay](/docs/multiplayer/keys) | Each person's own account, or the host's keys with a budget |
| [Turns](/docs/multiplayer/turns) | What happens when someone goes offline mid-turn, queues, schedules and approvals |
| [Presence](/docs/multiplayer/presence) | Who's here and what they're looking at |
| [Security model](/docs/multiplayer/security) | What the host, a relay and other members can and can't do |
| [Chamber, the protocol](/docs/multiplayer/protocol) | The open protocol underneath |
| [Roadmap](/docs/multiplayer/roadmap) | What's shipped and what's next |

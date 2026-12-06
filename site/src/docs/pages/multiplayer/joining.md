# Joining a project

Someone shared a project with you and sent a link or a code. Here's how to get in.

## Before you start

- Turn on **Settings → Multiplayer → Shared projects**.
- If the project runs turns on each person's own account (most projects shared from a Mac), you need a provider key to message agents. Viewing works without one.

## Join

1. Press ⌘K and choose **Join a project…**.
2. Paste the invite link. Or type the code, and the **Address** it came with (`wss://…`).
3. Check the sheet:
   - who invited you, and as what: "Tobi invited you as a Collaborator."
   - **Computer**: the host's name and its fingerprint, the long code that identifies it.
   - **You can**: what your role allows, and where commands run: "Commands run on Tobi's Mac, not on your computer."
   - **Expires**: when the invite stops working.
4. Enter **Your name** and click **Join**.
5. Read the six-digit code on the waiting screen to the person who invited you. When they let you in, the project appears with its threads.

With a code instead of a link, Muon can't check the computer in advance and says so: compare the code on the next screen with the person who invited you.

> Clicking a `muon://join` link doesn't open Muon yet. Copy the link and paste it into **Join a project…**.

## If it doesn't work

| Message | Means |
|---|---|
| This invite has expired. Ask … for a new one. | Its time ran out. |
| This invite isn't valid. | The link was changed or cut off when it was copied. |
| This invite was already used. / was revoked. | Ask for a new one. |
| You weren't let in. | The person who invited you chose Deny. |
| … is plain ws:// on a network that can read it. | The host isn't reachable securely from your network. See [Reaching your Mac](/docs/multiplayer/reaching). |

## Once you're in

The project shows as a tab like your own, labeled with the computer it runs on, like `Tobi's Mac`. The composer says "Message the agent on Tobi's Mac". If the host goes offline, the label says `Tobi's Mac · offline`, and sending waits until it's back; nothing is queued in the meantime.

To leave, right-click the project's tab → **Leave project…**. Your queued messages are withdrawn, turns running on your account pause so others can continue them, and your threads stay in the project.

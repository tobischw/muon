# Joining a project

Someone shared a project with you and sent a link or a code. Here's how to get in.

## Before you start

- There's nothing to turn on. Joining turns on **Settings → Multiplayer → Shared projects** by itself.
- If the project runs turns on each person's own account (most projects shared from a Mac), you need a provider key to message agents. Viewing works without one.

## Join

1. Click the `muon://join` link. Muon opens, also if it wasn't running, with the join sheet filled in. Or press ⌘K, choose **Join a project…**, and paste the link, or the code with its address (`7KQ4-XM2P-9DRT-Q3VB wss://…`). A link pasted with the message around it works too.
2. Check the sheet:
   - who invited you, and as what: "Tobi invited you as a Collaborator."
   - **Computer**: the host's name and its fingerprint, the long code that identifies it.
   - **You can**: what your role allows, and where commands run: "Commands run on Tobi's Mac, not on your computer."
   - **Expires**: when the invite stops working.
3. Enter **Your name** and click **Join**. Nothing is sent before you do.
4. Read the code on the waiting screen to the person who invited you. When they let you in, the project opens with its threads.

With a code whose address no team names, Muon can't check the computer in advance and says so: compare the code on the next screen with the person who invited you.

## From your team's servers

With a [team extension](/docs/multiplayer/teams) installed, **Join a project…** lists the team's servers under the field, each with the projects it lists for you and a **Join** button. Until this Mac is a member of a server, its row says "Ask to join to see its projects." Click **Ask to join**, read your code to whoever runs the server, and once they let you in, its projects show. A team invite link does the same.

## If it doesn't work

| Message | Means |
|---|---|
| That isn't an invite link or code. | What you pasted has no link or code in it. |
| This invite has expired. Ask … for a new one. | Its time ran out. |
| This invite isn't valid. | The link was changed or cut off when it was copied. |
| This invite was already used. / was revoked. | Ask for a new one. |
| You weren't let in. | The person who invited you chose Deny. |
| The host didn't answer in time. | Their Mac is asleep, offline, or not reachable from your network. |
| … is plain ws:// on a network that can read it. | The host isn't reachable securely from your network. See [Reaching your Mac](/docs/multiplayer/reaching). |
| Your organization turned shared projects off on this Mac. | Your IT keeps shared projects off with [managed settings](/docs/multiplayer/teams#managed-settings). |

## Once you're in

The project shows as a tab like your own, labeled with the computer it runs on, like `Tobi's Mac`. The composer says "Message the agent on Tobi's Mac". If the host goes offline, the label says `Tobi's Mac · offline`, and sending waits until it's back; nothing is queued in the meantime.

To leave, right-click the project's tab → **Leave project…**. Your queued messages are withdrawn, turns running on your account pause so others can continue them, and your threads stay in the project.

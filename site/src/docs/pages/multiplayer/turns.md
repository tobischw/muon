# Turns

A turn is what an agent does in reply to a message. In a shared project, a turn belongs to whoever sent the message, and runs on their account.

## Who's who

Once a second person writes in a thread, messages show their author. A turn that ran in someone else's Muon starts with their avatar ("Ran in Ana's Muon"), and queued messages show their author: "Ana · next turn".

## When someone goes offline mid-turn

If Ana's Muon disconnects during her turn, the turn waits two minutes, then pauses: "Paused · Ana's Muon went offline at 14:02". Ana can **Resume** when she's back. Others who can send can **Continue on my account**, which asks first and then uses their key, or **Stop** it. A turn never moves to someone else's account on its own. Leaving a project pauses your turns the same way.

A queued message whose author is offline offers **Run on my account** to collaborators and **Move to end** to approvers.

## Scheduled threads

A scheduled thread runs on the account of whoever set it up, when it's due and their Mac is on (**Settings → Multiplayer → Run my scheduled threads**). If they're away, others can **Run on my account**. After 12 hours it gives up: "Missed the 14:00 run. Ana was offline." On the host's keys, schedules run on the host.

## Approvals

Once anyone besides the owner writes in a thread, it can't run freer than the project's floor, set from **Settings → Multiplayer → Permissions with others** when it's first shared:

- **Auto-edit**, the default: agents edit freely, and commands that aren't read-only wait for an approver.
- **Ask**: edits and commands both wait.

Approvers see **Allow once** and **Deny**; others see "Waiting for an approver." Approvers can't allow their own turn's requests, except the owner. **Always allow** needs an Admin, and **Auto-allow** the owner.

## Subagents

Turns that run in a member's Muon don't start subagents yet. Turns on the host do.

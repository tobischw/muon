# Turns

A turn is what an agent does in reply to a message. In a shared project, a turn belongs to the person who sent the message, and runs on their account. Here's what happens when people come and go.

## Whose turn it is

A turn that ran in someone else's Muon starts with their avatar; hover it for "Ran in Ana's Muon". Your own turns, and turns on the host's keys, show none.

Messages show their author once a second person has written in a thread. Messages waiting to be read show their author too: "Ana · next turn".

## When someone goes offline mid-turn

If Ana's Muon disconnects while her turn runs, the turn holds for two minutes in case she's back. Then it pauses where it stopped:

> Paused · Ana's Muon went offline at 14:02

- **Resume** is shown to Ana when she's back.
- **Continue on my account** is shown to others who can send. It asks first, "Continue Ana's turn on your account?", and the rest of the turn uses your key. The transcript then says "Sam took over this turn."
- **Stop** ends it.

Turns never move to someone else's account on their own. Leaving a project pauses your running turns the same way.

## Queued messages

A message waiting for the next turn whose author is offline shows "Waiting for Ana", with **Run on my account** for collaborators and **Move to end** for approvers.

## Scheduled threads

In a project where each person pays their own way, a scheduled thread runs on the account of whoever set it up, when it's due and their Mac is on. **Settings → Multiplayer → Run my scheduled threads** (on by default) lets yours run without asking.

If its person is away, others can **Run on my account** or choose **Not now**. After 12 hours it gives up: "Missed the 14:00 run. Ana was offline." With the host's keys, schedules run on the host.

## Approvals

Once anyone other than the owner has written in a thread, the thread can't run freer than the project's floor, **Permissions with others** (**Settings → Multiplayer**, for newly shared projects):

- **Auto-edit** (the default): agents edit freely, but commands that aren't read-only wait for an approver.
- **Ask**: edits and commands wait for an approver.

Approvers and admins see **Allow once** and **Deny** on the request. Everyone else sees "Waiting for an approver." An approver can't allow a request from their own turn ("Your own turn asked for this, so another approver answers it"), except the owner, whose turns run on their own Mac. **Always allow** needs an Admin, and **Auto-allow** only the owner.

## Subagents

Turns that run in a member's Muon don't start subagents yet; the agent does the work itself. Turns on the host, the owner's own included, use subagents as usual.

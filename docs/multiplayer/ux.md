# Multiplayer: what people see

How sharing a project feels in Muon. The protocol behind it is [`protocol.md`](protocol.md) (Chamber 0.1); the build order is [`plan.md`](plan.md).

The rules from `CLAUDE.md` apply throughout: agents first, quiet black and white, Inter, very little text, color only for meaning. Multiplayer adds one meaning that earns color: **a person's color**, used for their avatar, their cursor and their presence dot, exactly like per-agent colors. Nothing else changes color. No banners for routine things, no tinted boxes, no "collaborate seamlessly" copy.

## 1. Principles

1. **Always say whose computer.** Every view of a shared project names the machine its agents run on.
2. **Who did what is never ambiguous.** Every message, answer and change shows a person, once more than one person is involved.
3. **One person working alone sees nothing new.** All of this appears only when a project has more than one member.

## 2. "You're on Tobi's Mac"

The computer a project runs on is shown in three places, all the time:

- **Sidebar, project row:** the project name, then the computer in muted text: `shop-app · Tobi's Mac`. For your own machine nothing is added; local is the default and needs no label.
- **Thread header,** beside the title: a small computer glyph and the name, `Tobi's Mac`. Hover: "Agents in this thread run on Tobi's Mac. Files, commands and tests run there, not on your computer."
- **Composer placeholder:** "Message the agent on Tobi's Mac".

States of the indicator:

| State | Shows |
|---|---|
| Your own computer | Nothing (single player) or `This Mac` once the project is shared, so the owner also knows it's theirs |
| Someone else's computer | `Tobi's Mac` |
| A server | `build-box` or `Acme server`; hover adds "Runs in a sandbox" when the host says so |
| Offline | `Tobi's Mac · offline` in muted text (§11) |

The name is the one you accepted when joining. If the host renames itself, a one-line notice in the project row offers "Rename to Tobi's Studio?"; nothing changes on its own.

Sharing your own computer adds one quiet glyph to the window's title area while anyone else is connected, with the count: `2 here`. Clicking it opens the members panel (§9). It's the reminder that other people can see this project and can ask agents to run things on your machine.

## 3. Sharing a project

From the project's menu: **Share…**. One dialog, top to bottom:

```text
Share shop-app

  Name        [ Mom                          ]
  Role        ( Viewer ▾ )      Can see threads, diffs and files.
  Expires     ( 1 day ▾ )
  [x] Ask me before they join

  Reachable through   Tailscale (tobis-mac.tail4a2b.ts.net)    Change

  [ Copy link ]   [ Show code ]
```

- **Role** starts at Viewer, the least access. Each option has one line saying what it allows, in plain words:

| Role | Line under it |
|---|---|
| Viewer | Can see threads, diffs and files. |
| Commenter | Can also comment. |
| Collaborator | Can also message agents. Agents run on this Mac. |
| Approver | Can also allow commands and merge. |
| Admin | Can also invite people and change settings. |

- **Ask me before they join** is on, and can't be turned off for Collaborator and above.
- **Reachable through** shows how others will connect: Tailscale when this Mac has it, a relay if one is set up, or "Not reachable from other networks yet" with a Set up link. It checks before you send anything, so you don't share a link that can't work.
- The first time you share a project, the dialog has one more section, above the buttons:

```text
  Everyone you invite sees every thread in shop-app, including what agents ran
  and printed. They can't see your other projects, your keys or your settings.
  Commands they ask for wait for an approver.

  Daily budget per person   ( $5 ▾ )      Your keys pay for their turns.
  [x] Keep this Mac awake while shared
```

**Copy link** copies a `muon://join#…` link. **Show code** shows `7KQ4-XM2P-9DRT-Q3VB` large, with the address underneath, for reading out loud.

## 4. Joining

Opening a link (or **Join a project…** in the menu, pasting a link or typing an address and code) shows one sheet:

```text
Join shop-app

  Tobi invited you as a Collaborator.

  Computer     Tobi's Mac
               7Q2M X4KD HW3R A5NT J6BZ YFE2 LUQ8 C3VA
  You can      see threads, diffs and files, and message agents.
               Agents run on Tobi's Mac, not on your computer.
  Expires      tomorrow at 14:02

  Your name    [ Gisela                    ]

  [ Join ]   Cancel
```

- Joining by code adds one line under the fingerprint: "Muon couldn't check this computer in advance. Compare the code on the next screen with Tobi."
- If the invite was edited, expired or used up, the sheet says so in one line and offers nothing else: "This invite has expired. Ask Tobi for a new one."

After **Join**, the waiting screen:

```text
  Read this code to Tobi

        482 913

  Waiting for Tobi to let you in…
```

When admitted, the sheet closes and the project appears in the sidebar under a group for that computer, with its threads. The first thread view shows one muted line at the top of the transcript, once: "Everyone in shop-app sees what's in its threads."

## 5. Letting someone in

The inviter (and every admin of the project) gets a notification, and a row at the top of the sidebar's Needs you section:

```text
  Mom wants to join shop-app as Collaborator      code 482 913      [ Let in ]  Deny
```

Hovering **Let in** shows: "Only if Mom reads you the same code." If two people wait on one link, both rows show, with different codes; that's how a forwarded link gets caught. A denied person sees "Tobi didn't let you in." and nothing more.

## 6. Who's here: presence

- **Sidebar.** A thread row shows up to three small avatars (initials in the person's color) on the right when people are looking at it; more is `+2`. The project row shows how many people are in the project now.
- **Thread header.** The same avatars, larger, beside the computer name. Hover an avatar: name, role, and what they're looking at ("Viewing the diff").
- **Transcript.** When someone types in this thread's composer, one muted line at the bottom: "Ana is typing". Never more than one line; with several, "Ana and Sam are typing".
- **Files and diffs.** Another person's selection shows as a thin cursor in their color with their initials on hover, the way an agent's focus already shows. No name tags floating over code.
- **Browser panel.** People on the same page show as avatars in the panel's address bar. No shared cursor on pages in M2.

Presence fades when someone has been idle for 30 seconds. Avatars of people who are offline aren't shown anywhere except the members panel.

## 7. Who said what

Once a second person has written in a thread, user messages show who wrote them:

```text
  Ana                                                      14:02
  can you make the cart total include tax?

  ◐ agent  Reading src/cart.ts …

  You                                                      14:05
  and round to cents, please
```

- The name sits where the timestamp already is, with a small dot in the person's color before it; the text itself stays black. Your own messages say **You**.
- Agent rows are unchanged. The agent is never shown with a person's name or color.
- Things people do appear as single muted lines in the transcript, the way notices do now: "Sam stopped the agent." "Tobi switched to Opus." "Ana renamed this thread."
- Queued and steering messages waiting for the agent show their author in the pending list: "Ana · next turn", "Sam · at the next step".
- Threads in the sidebar don't show who started them unless you hover (the stats card gains "Started by Ana").

**Mentions.** Typing `@` offers people and external agents together, people first. A message that mentions you gives a notification and a dot on the thread. An agent's question addressed to you is shown with "for you" and goes into your Needs you list; one addressed to someone else shows "for Ana" and can be answered by Ana or an approver.

**Comments** (commenters and up) attach to a transcript item, a diff line or a file line. They show as a small count in the margin; clicking opens a short thread under the item. They're for people: the agent doesn't see them unless a collaborator chooses **Send to agent** on one, which sends it as that collaborator's message, quoting the comment and its author.

## 8. Approvals

A permission prompt in a shared project looks like today's, with one line added above the command:

```text
  Ana's turn wants to run
  pnpm install

  [ Allow once ]   Deny        (Always allow: admins only)
```

- **Approvers** see the buttons, and the prompt goes into their Needs you list with a notification.
- **Everyone else** sees the same card without buttons, and a muted line: "Waiting for an approver: Tobi, Sam". The agent row shows "waiting for approval", as it does now.
- If self-approval is off and it's your own turn, you see "Needs another approver."
- **After:** the card collapses to one line, "Allowed by Sam", or "Denied by Tobi".
- **Two at once:** whoever is second sees the card update to "Sam already allowed this." Nothing else.
- When a thread first becomes shared-input (someone other than the owner wrote in it) while the owner's default is Auto-allow, one muted line in the transcript says so: "Commands in this thread now ask an approver, because others are writing in it." Shown once per thread.

## 9. Members panel

A dock panel, **People**, opened from the title-area glyph, the project menu or ⌘K. One list per project:

```text
  shop-app                                           Invite…

  ● Tobi        Owner         This Mac
  ● Ana         Approver      viewing Fix cart tax
  ○ Sam         Collaborator  2 hours ago
  ○ Mom         Collaborator  yesterday

  Invites
    Design review link   Viewer   2 of 5 used   expires Fri    Revoke
```

- Click a person: their role (admins can change it, within the limits in protocol §4.1), their devices with fingerprints, today's usage and budget, and **Remove from shop-app**.
- Members who aren't admins see the list without the controls, and their own usage.
- Admins also get **Activity**, the audit log as a plain list: "Ana let in Sam · 14:02", "Tobi changed Sam to Approver · 14:10".

## 10. Leaving, removing, and in-flight work

**Leaving** (project menu, **Leave shop-app**):

```text
  Leave shop-app?
  Your queued messages are withdrawn. Threads you started keep running on
  Tobi's Mac, and stay visible to others.
  [ Leave ]  Cancel
```

**Removing someone** (members panel):

```text
  Remove Ana from shop-app?
  Agents working on Ana's messages stop, and her queued messages are withdrawn.
  Her threads stay. She keeps what she has already seen.
  [ Remove ]  Cancel
```

- The removed person sees, at once: "Tobi removed you from shop-app." The project leaves their sidebar; their drafts for it are kept for a day in case they're invited again, then dropped.
- In transcripts, their messages stay, under "Ana (removed)".
- Questions that were addressed only to them become open to everyone in the thread.

**Unsharing** a project (owner or admin) works like removing everyone, after one confirmation that says how many people lose access.

## 11. When the host is offline

When the computer can't be reached (asleep, quit, no network):

- The project row and thread header show `Tobi's Mac · offline` in muted text, and when it was last seen on hover: "Last reachable at 14:02".
- Threads stay readable from your copy (if the project allows copies). Agents' last known status shows, with no live line.
- The composer stays usable for drafting; **Send** is disabled with "Tobi's Mac is offline." Nothing is queued on your side: a message sent hours later could act on a project that has moved on, and nobody else could see it waiting.
- Presence avatars disappear.
- When it comes back, the view catches up from where it left off, and one muted line marks the gap in each thread that changed: "Back · 3 updates".
- On the host's side, "Keep this Mac awake while shared" (in the share dialog and the members panel) prevents sleep while a shared project has running agents. For a project people rely on, the members panel suggests moving it to an always-on runner, once.

## 12. Editing files (M3)

Muon's code view is read-only today, so this arrives with an editor for people:

- Clicking **Edit** on a file in a shared thread takes the lease. The tab shows "Editing"; everyone else sees "Ana is editing" in the tab and her text appear live, read-only.
- If someone else holds the lease, **Edit** is replaced by "Ana is editing" and her avatar.
- Saving over a file an agent changed in the meantime opens the compare view with three columns (what you started from, yours, now) and **Keep mine**, **Keep theirs**, **Merge**.
- An agent that tries to write the file while you hold the lease shows, in its step list, "Waited: Ana is editing src/cart.ts".

## 13. Copy reference

Short, plain, and the same everywhere:

| Situation | Text |
|---|---|
| Forbidden action (rare: the UI hides what you can't do) | "Needs the Approver role in shop-app." |
| Deleted while typing | "Tobi deleted this thread. Your draft is kept." |
| Host key changed | "This isn't the computer you joined. Ask Tobi for a new invite." |
| Budget reached | "Your daily budget in shop-app is used up. It resets at midnight, or ask Tobi to raise it." |
| Turn paused at budget | "Waiting: Ana's daily budget is used up" |
| Rate limited | "Too many messages. Try again in a few seconds." |
| Invite problems | "This invite isn't valid." / "has expired." / "has been used." / "was withdrawn." |
| Plain http to a public address | "Tobi's Mac isn't reachable securely at this address." |

## 14. Not shown

To keep the interface quiet, these are deliberately left out: join and leave toasts (they're in Activity and the members panel), read receipts, "seen by" lists under messages, cursors following people's mouse across the window, avatars of offline people outside the members panel, and any badge or color for roles beyond the text.

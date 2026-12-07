# Multiplayer: what people see

How sharing a project feels in Muon. The protocol behind it is [`protocol.md`](protocol.md) (Chamber 0.1); the build order is [`plan.md`](plan.md).

The rules from `CLAUDE.md` apply throughout: agents first, quiet black and white, Inter, very little text, color only for meaning. Multiplayer adds one meaning that earns color: **a person's color**, used for their avatar, their cursor and their presence dot, exactly like per-agent colors. Nothing else changes color. No banners for routine things, no tinted boxes, no "collaborate seamlessly" copy.

## 1. Principles

1. **Always say whose computer.** Every view of a shared project names the machine its agents work on: where files, commands and tests run.
2. **Who did what is never ambiguous.** Every message, answer and change shows a person, once more than one person is involved.
3. **One person working alone sees nothing new.** All of this appears only when a project has more than one member.
4. **Your turns use your account.** In a project shared from someone's desktop, what you ask the agents for runs on your own provider keys and spending limits, while files and commands stay on that desktop. Muon never moves a turn to someone else's account without that person asking (§9).

## 2. "You're on Tobi's Mac"

The computer a project runs on is shown in three places, all the time:

- **Sidebar, project row:** the project name, then the computer in muted text: `shop-app · Tobi's Mac`. For your own machine nothing is added; local is the default and needs no label.
- **Thread header,** beside the title: a small computer glyph and the name, `Tobi's Mac`. Hover: "Agents in this thread run on Tobi's Mac. Files, commands and tests run there, not on your computer."
- **Composer placeholder:** "Message the agent on Tobi's Mac". The model picker beside it lists your own models; hover: "Your Anthropic key. Commands run on Tobi's Mac."

States of the indicator:

| State | Shows |
|---|---|
| Your own computer | Nothing (single player) or `This Mac` once the project is shared, so the owner also knows it's theirs |
| Someone else's computer | `Tobi's Mac` |
| A server | `build-box` or `Acme server`; hover adds "Runs in a sandbox" when the host says so |
| Offline | `Tobi's Mac · offline` in muted text (§12) |

The name is the one you accepted when joining. If the host renames itself, a one-line notice in the project row offers "Rename to Tobi's Studio?"; nothing changes on its own.

Sharing your own computer adds one quiet glyph to the window's title area while anyone else is connected, with the count: `2 here`. Clicking it opens the members panel (§10). It's the reminder that other people can see this project and can ask agents to run things on your machine. While a shared project is open, the title bar shows its people instead (§6).

## 3. Sharing a project

From the project's menu: **Share…**. It's there even while shared projects are off: sharing turns them on (`multiplayer.enabled`), and until someone shares or joins, Muon stays single-player. Settings keeps the switch to turn them off again. An organization whose managed settings lock them off hides Share and Join instead.

One dialog, top to bottom:

```text
Share shop-app

  Name        [ Mom                          ]

  ✓ Pair with someone    One person, on their own keys. Commands wait for you.
    Small team           Up to 10 people for a week, each on their own keys.
    Review only          See threads, diffs and files, and comment.
    Demo or class        Up to 30 people for an hour, on this Mac's keys, $2 a day each.
  Adjust

  [ Copy link ]   [ Show code ]
```

- **Presets come first** (docs/multiplayer/teams.md): one line each, an installed team's on top, then those of extensions (the bundled `muon.sharing` ships the four above). Picking one fills every field. Nothing is picked at first, and the buttons wait for a pick or for Adjust, so nobody shares by accident with terms they didn't see.
- **Adjust** shows the fields, filled in from the pick:

```text
  Role                ( Collaborator ▾ )   Can also message agents, on their own account. …
  Expires             ( 1 day ▾ )
  For                 ( 1 person ▾ )
  Turns use           ( Each person's own account ▾ )     first share only
  Daily budget        ( $2 ▾ )                            with this Mac's keys
  Waits for approval  ( Commands ▾ )                      or "Edits and commands"
```

  Changing a field clears the pick's check. With no presets (the extension is off), the fields show straight away. What a preset leaves out comes from the team's defaults, then the `multiplayer.*` settings.
- **Role** starts at Viewer, the least access. Each option has one line saying what it allows, in plain words:

| Role | Line under it |
|---|---|
| Viewer | Can see threads, diffs and files. |
| Commenter | Can also comment. |
| Collaborator | Can also message agents, on their own account. Commands run on this Mac. |
| Approver | Can also allow commands and merge. |
| Admin | Can also invite people and change settings. |

- **Everyone waits for you to let them in** (§5). There's no option to skip it, so the dialog doesn't show one.
- **Turns use** starts at "Each person's own account" on a desktop: everyone's messages run on their own provider keys and limits. The other choice, "This Mac's keys", pays for everyone from your keys and adds the daily budget below. On a runner or server the default is the machine's keys.
- **Who can reach this Mac.** The first time a project is shared, the dialog opens with a short check, above the presets: Tailscale, each relay (Muon registers with it for real, with a throwaway key, so a registration this Mac already holds stays up), and whether people on the same network can connect directly (`multiplayer.lan`, or `multiplayer.listen` open beyond this Mac). It says the result in a line, with at most one fix, and never holds up sharing:

| Found | Line | Fix |
|---|---|---|
| A relay that answered | People on other networks can reach this Mac through relay.acme.dev. | |
| A relay that didn't | relay.acme.dev didn't answer. | Set up a relay (opens Settings) |
| Only Tailscale | Only people on your tailnet can reach this Mac, through Tailscale. | Set up a relay |
| Tailscale and the local network | Only people on your tailnet or the same network can reach this Mac. | Set up a relay |
| Only the local network | Only people on the same network can reach this Mac. | Install Tailscale (tailscale.com) |
| Nothing | Nobody on another computer can reach this Mac yet. | Install Tailscale |

- **Reachable through**, once the project is shared, shows how others connect: Tailscale when this Mac has it, a relay if one is set up, the same network with this Mac's local address, or "Not reachable from other networks yet" with a Set up link.
- **Listed for the team**, once the project is shared: members of this computer (people in any of its projects, and anyone let in to the computer itself, §4) see the project's name and an optional one-line description in Join, and can ask to join it. Nothing else about it is shown until someone lets them in. Off by default.
- The first time you share a project, the dialog has one more section, above the buttons:

```text
  Everyone you invite sees every thread in shop-app, including what agents ran
  and printed. They can't see your other projects, your keys or your settings.
  Their turns use their own keys. Commands they ask for run on this Mac and
  wait for an approver.

  [x] Keep this Mac awake while shared
```

With "This Mac's keys" chosen, the section gains one row, and its third line becomes "Your keys pay for their turns.":

```text
  Daily budget per person   ( $5 ▾ )
```

**Copy link** copies a `muon://join#…` link. **Show code** shows `7KQ4-XM2P-9DRT-Q3VB` large, with the address underneath, for reading out loud.

## 4. Joining

Three ways in, one sheet:

- **Opening a link.** `muon://join#…` links open Muon, also when it wasn't running, and bring up the sheet with the invite filled in. Only `muon://join` is taken; any other `muon://` path, or a link whose signature doesn't check out, is ignored. Nothing is sent until the person clicks **Join**.
- **Join a project…** in ⌘K, always there (joining turns shared projects on). The field takes a pasted link, also inside a message, or a code, alone or with the address after it (`7KQ4-XM2P-9DRT-Q3VB wss://…`), as **Show code** shows them.
- **A team's servers.** With a team profile installed (teams.md), the sheet lists each of its servers under the field, with the projects it lists for you:

```text
  Acme build server
    shop-app     Storefront and checkout           [ Join ]
    docs-site    The public docs                   [ Join ]
```

  With company sign-in (§4a), the server's projects show in the sidebar instead, and those the server's rules cover open at once. Without it, joining from the list goes to the waiting room like an invite, and an admin of the project lets you in. The server's key comes from the team, so nothing is trusted on first use. Until this Mac is a member of the server, the row says "Ask to join to see its projects." with **Ask to join**, which waits for the server's owner to let you in; a team invite (`muon-runner team-invite`), opened like any link, does the same. A server that can't be reached says so in one line.

The sheet for an invite:

```text
Join shop-app

  Tobi invited you as a Collaborator.

  Computer     Tobi's Mac
               7Q2M X4KD HW3R A5NT J6BZ YFE2 LUQ8 C3VA
  You can      see threads, diffs and files, and message agents.
               Your turns use your own keys. Commands run on
               Tobi's Mac, not on your computer.
  Expires      tomorrow at 14:02

  Your name    [ Gisela                    ]

  [ Join ]   Cancel
```

- Joining by code adds one line under the fingerprint: "Muon couldn't check this computer in advance. Compare the code on the next screen with Tobi." Not when the address is a team's server: its key is known.
- In a project that runs on the host's keys, the second line reads "Turns use Tobi's Mac's keys, with a daily budget."
- If the invite was edited, expired or used up, the sheet says so in one line and offers nothing else: "This invite has expired. Ask Tobi for a new one."
- Other failures are one line too: "The host didn't answer in time.", "Your organization turned shared projects off on this Mac."

After **Join**, the waiting screen, with the code large:

```text
  Read this code to Tobi

        482 913

  Waiting to be let in…
```

Asking a team's server, it reads "Read this code to whoever runs Acme build server". Let in to the server itself, the sheet goes back to the list, now with its projects.

When admitted, the sheet closes and the project appears in the sidebar under a group for that computer, with its threads. The first thread view shows one muted line at the top of the transcript, once: "Everyone in shop-app sees what's in its threads."

## 4a. Signing in with your company

When a team profile names the company's identity provider (sso.md), its servers don't need invites for the people the provider vouches for.

**Before signing in.** The start page shows one row per team with sign-in, above the recent projects, and the Join sheet shows it above the team's servers:

```text
  Acme                                         [ Sign in with Acme ]
```

On a fresh install with such a team (IT installed it with managed settings), onboarding ends on this row. Clicking it opens the system browser at the company's sign-in page; Muon shows "Finish signing in in your browser." with **Cancel**. Most people are already signed in there, so the browser comes back at once and says "Signed in. You can close this tab."

**After signing in.** The sidebar's **Team** view lists each of the team's servers, under its name in muted text. Its icon is in the activity bar only on a Mac with such a team:

```text
  ACME BUILD SERVER
    shop-app                                   ← in it: a project row like any other
    docs-site            Open                  ← a rule covers it: opens at once
    infra                Ask to join           ← no rule: an admin lets you in
```

- Projects you're in open as a project tab when clicked, with their threads and the computer label (§2) as always.
- Projects you can open are muted, one line each, with the action on hover. **Open** joins at once and the row becomes a project. **Ask to join** shows "Asked · waiting for an admin" in place, with the code, and the admin sees the request as in §5.
- A project's one-line description shows on hover.
- The section shows nothing else: no counts, no badges. A server that can't be reached shows its name and "offline".

**Signed in, in Settings → Multiplayer**, one row per team server:

```text
  Acme build server    ana@acme.com                       Sign out
```

**Sign out** asks once ("Sign out of Acme build server? Its projects leave your sidebar. Your threads there stay.") and forgets the server on this Mac. The server keeps the person's other devices.

**When it ends.** After a week (the server's choice), or when the server says so, the section shows the server's name with **Sign in again**; one click, usually no typing. If the company removed the person, the projects leave the sidebar with one line: "Your Acme account no longer has access to Acme build server." If the person's account isn't allowed on the server at all, the sign-in ends with "Your Acme account can't use Acme build server." and nothing changes.

**What doesn't change.** Whose keys pay is the project's policy (§9): in a project where each person's turns use their own account, Muon asks for a provider the first time they message an agent ("Add a provider to message agents. Your turns use your own keys."). Invites, codes and the waiting room stay for everyone outside the company.

## 5. Letting someone in

The inviter (and every admin of the project) gets a notification, and a row at the top of the sidebar's Needs you section:

```text
  Mom wants to join shop-app as Collaborator      code 482 913      [ Let in ]  Deny
```

Hovering **Let in** shows: "Only if Mom reads you the same code." If two people wait on one link, both rows show, with different codes; that's how a forwarded link gets caught. A denied person sees "Tobi didn't let you in." and nothing more.

The same request shows in a few more places, so it isn't missed:

- **Toast.** "Mom wants to join shop-app as Collaborator", the code in large spaced digits, **Let in** and **Deny**. It stays until it's answered, dismissed or the request lapses.
- **System notification**, while Muon is in the background and notifications are on: "Mom wants to join shop-app", with the code. Coming back to Muon opens the Multiplayer panel on the request. A new device of your own doesn't notify; you just set it up.
- **Multiplayer panel.** A "Wants to join" section at the top lists every request, this project's first: name, device, role, how long ago, the code, and the two buttons.
- **Badges.** The Multiplayer icon in the activity bar counts the requests, the project's tab gets the waiting dot, and the Dock badge counts them with the threads that need you.

Once a request is let in or denied, on any of your devices or by another admin, or lapses, it goes from all of these.

## 6. Who's here: presence

**Avatars.** A person is their picture in a circle when they set one, else their initials in their color. The initials show while a picture loads and whenever it can't. With a picture, their color stays as a thin ring inside the circle, so two people with similar photos still look different. Fading for idle people and the ring that separates overlapping avatars apply either way. People waiting to join have no picture yet: it reaches the host once they're in.

**Your picture** is in Settings → Multiplayer, at the top, beside **Your name**: **Choose…**, or drop an image on the row, and **Remove**. Muon crops it to a square and makes it small before anyone sees it, and sends it to each computer you share projects on when you connect and whenever you change it. A team server may use the picture from your company account until you set one (protocol §2.10).

- **Title bar,** while the open project is shared, the way a shared doc shows who's in it: the others connected to its computer as overlapping avatars, up to four and then `+2`, and **Share** (or **Invite** for an admin on someone else's computer). People in this project now have a ring in their color and come first; idle ones, or ones in another project there, are faded. You aren't in it. Hover an avatar: name, role, and what they're looking at ("Viewing Fix login redirect · the diff"). Click it to go there: their thread, and the diff or file they have open. People waiting to join show as a count beside it (§5).
- **Project tab.** A small shared mark, with how many others are in the project now, and the computer's name when it's someone else's.
- **Sidebar.** A thread row shows up to three small avatars on the right when people are looking at it; more is `+2`. The project row shows how many people are in the project now.
- **Thread header.** The same avatars, larger, beside the computer name. Hover an avatar: name, role, and what they're looking at ("Viewing the diff").
- **Transcript.** When someone types in this thread's composer, one muted line at the bottom: "Ana is typing". Never more than one line; with several, "Ana and Sam are typing".
- **Timeline.** Where each other person in this transcript is scrolled to, as a small dot in their color on the rail's inner edge, beside the steps; idle people's dots fade where they last were, and several at one spot stack. Hover: "Ana is here". Click: scroll there.
- **Following.** **Follow** in a person's hover card in the thread header: your transcript goes where theirs is, and into the thread they move to, until you scroll yourself or press Esc. One quiet line says "Following Ana · Esc to stop". Esc stops following before it would stop an agent.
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

- The name sits where the timestamp already is, with the person's picture, small, before it, or a dot in their color without one; the text itself stays black. Your own messages say **You**.
- Agent rows are unchanged. The agent is never shown with a person's name or color.
- A turn that ran in someone else's Muon shows their small avatar at the start of the turn, so it's visible without hovering. Your own turns, and turns on the host's keys, show none. The stats card adds the detail on hover: "Ran in Ana's Muon · Sonnet 4.5". It's not repeated on every row. A handover is one muted line: "Sam took over this turn."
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
- Approvers don't allow their own turns' prompts unless the project allows it, so on your own turn you see "Needs another approver." The owner's turns are the exception: they run on the owner's own Mac.
- **After:** the card collapses to one line, "Allowed by Sam", or "Denied by Tobi".
- **Two at once:** whoever is second sees the card update to "Sam already allowed this." Nothing else.
- When a thread first becomes shared-input (someone other than the owner wrote in it) while the owner's default is Auto-allow, one muted line in the transcript says so: "Commands in this thread now ask an approver, because others are writing in it." Shown once per thread.

## 9. Turns on your account

In a project shared from someone's desktop, the agent's model runs on the account of whoever asked. Files, commands and tests are on Tobi's Mac, but your messages use your provider keys and your spending limits.

- **Model picker.** The composer's picker lists your own models, as in your own projects. People in one thread can use different models; each turn's stats card names its model.
- **No provider yet.** A collaborator who hasn't added a provider sees the composer disabled, with one line: "Add a provider to message agents. Your turns use your own keys." and a link to Settings. If the owner pays for them (§10, M2), the composer works and its hint says "Your turns use Tobi's keys, up to $5 a day."
- **Usage.** What you use in a shared project counts towards your own limits, as anywhere else. The members panel shows everyone's usage, marked "reported by their Muon".
- **Steering someone else's turn.** While Ana's turn runs, the composer says under the send button: "Reaches Ana's turn at the next step, on her account." The mode menu's **Queue** makes it your own turn instead, after hers.

**When someone's Muon goes away mid-turn,** the turn waits where it stopped:

```text
  Paused · Ana's Muon went offline at 14:02

  [ Resume ]                               shown to Ana
  [ Continue on my account ]   Stop        shown to others who can send
```

- **Continue on my account** asks first: "Continue Ana's turn on your account? The rest of it uses your OpenAI key, starting from about 84k tokens of context."
- After a takeover, one muted line in the transcript: "Sam took over this turn."
- Your own paused turns are in your Needs you list when you come back, each with **Resume**.
- A queued message whose author is offline shows "Ana · waiting for Ana" in the pending list, with **Run on my account**, and **Move to end** for approvers.

**Scheduled threads:**

- A schedule's card names whose account runs it: "Every weekday at 9:00 · runs on Ana's account".
- Confirming a schedule an agent proposed says so on the button: **Confirm · runs on your account**.
- A run that's due while its person is away shows "Waiting for Ana" on the sidebar row. After 12 hours it becomes "Missed the 9:00 run. Ana was offline."
- The owner has one switch, in the members panel: "Run scheduled threads on my keys when their person is away", off by default.

**On a runner or a server,** turns use the machine's keys and none of this shows. The share dialog's budget applies, and the join sheet says "Turns use build-box's keys, with a daily budget."

## 10. Members panel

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

- Click a person: their role (admins can change it, within the limits in protocol §4.1), their devices with fingerprints, today's usage (and budget, when this Mac's keys pay), and **Remove from shop-app**.
- Beside each person the owner and admins can act on (protocol §4.1): **Disconnect** while they're connected, and **Remove**. The same two are in their avatar's hover card in the title bar, as **Disconnect** and **Remove from project**, so nobody has to open the panel to do it quickly.
- On the Mac that shares the project, the owner also gets **Stop sharing…** at the bottom of the panel, in a small menu beside **Share** in the title bar, and in the project tab's menu.
- In a project where each person's turns use their own account, the owner also sees **Uses my keys** for each person, with a daily budget beside it ($5 to start). For someone without a provider, such as a family member: their turns then run on this Mac's keys, under that budget. Off by default. (M2.)
- Members who aren't admins see the list without the controls, and their own usage.
- Admins also get **Activity**, the audit log as a plain list: "Ana let in Sam · 14:02", "Tobi changed Sam to Approver · 14:10".

## 11. Leaving, removing, and in-flight work

**Leaving** (project menu, **Leave shop-app**):

```text
  Leave shop-app?
  Your queued messages are withdrawn. Turns running on your account pause,
  and others can continue them on theirs. Your threads stay.
  [ Leave ]  Cancel
```

**Disconnecting someone** (avatar hover card or members panel) needs no confirmation: their connection closes now, and they stay a member. They see "Tobi disconnected you." with **Reconnect**, and the thread view says "Disconnected from Tobi's Mac. Reconnect". Their Muon doesn't reconnect on its own. Turns running on their account pause if they stay away (§9).

**Removing someone** (avatar hover card or members panel):

```text
  Remove Ana from shop-app?
  Their running turns stop.
  [ Remove ]  Cancel
```

- Their queued messages are withdrawn too, and their connection closes, unless another project on the same computer keeps them there.
- The removed person sees, at once: "Tobi removed you from shop-app." The project leaves their sidebar and its tab closes; their drafts for it are kept for a day in case they're invited again, then dropped. Reconnecting is refused.
- In transcripts, their messages stay, under "Ana (removed)".
- Questions that were addressed only to them become open to everyone in the thread.

**Stopping sharing** (owner only, on the Mac that shares it):

```text
  Stop sharing shop-app?
  Everyone is disconnected now. Running turns on their accounts pause.
  Members are kept, so sharing again brings them back. Open invites are revoked.
  [ Stop sharing ]  Cancel
```

- Everyone in it sees "Tobi stopped sharing shop-app." The project leaves their sidebar until it's shared again; then it comes back by itself, with everyone's roles.
- When nothing on the Mac is shared any more, it stops listening and leaves its relays.
- There's no separate pause: stopping and sharing again does that, and lets the owner choose the terms again.

## 12. When the host is offline

When the computer can't be reached (asleep, quit, no network):

- The project row and thread header show `Tobi's Mac · offline` in muted text, and when it was last seen on hover: "Last reachable at 14:02".
- Threads stay readable only if the project lets members keep copies, which is off by default. Otherwise the view keeps what was on screen, with "Tobi's Mac is offline." Agents' last known status shows, with no live line.
- If your own turn was running, it holds for two minutes and carries on if the Mac is back in time. After that it shows "Paused · Tobi's Mac went offline" and **Resume** once the Mac is back.
- The composer stays usable for drafting; **Send** is disabled with "Tobi's Mac is offline." Nothing is queued on your side: a message sent hours later could act on a project that has moved on, and nobody else could see it waiting.
- Presence avatars disappear.
- When it comes back, the view catches up from where it left off, and one muted line marks the gap in each thread that changed: "Back · 3 updates".
- On the host's side, "Keep this Mac awake while shared" (in the share dialog and the members panel) prevents sleep while a shared project has running agents. For a project people rely on, the members panel suggests moving it to an always-on runner, once.

## 12a. The Project panel

In a project someone shares with you, the Project panel shows the host's context document and shared memory (`MEMORY.md`), and keeps them current.

- Everyone in the project reads both. Edits, and the host's context agent rebuilding the document, show as they're saved. While the agent works, its card says "Building project context", as it does for the owner.
- **Edit** on the document, and **Add**, edit and delete on memory entries, are there for admins only. Others see the text without them. **Build context**, **Update now**, **Rebuild** and **Retry** stay with the owner: a build runs on the host's keys. Collaborators and up can **Stop** one.
- The byline names who wrote the document by hand: "Updated 5m ago · by Sam".
- There's no **Private memory** group, for anyone: a shared project's agents work for several people and use nobody's private memory, the owner's included. The owner's private entries are kept, and show again once the project isn't shared.
- To add a memory entry without the role, ask an agent to remember it. Writing `MEMORY.md` asks an approver first, unless the owner always allowed it.

## 13. Editing files (M3)

Muon's code view is read-only today, so this arrives with an editor for people:

- Clicking **Edit** on a file in a shared thread takes the lease. The tab shows "Editing"; everyone else sees "Ana is editing" in the tab and her text appear live, read-only.
- If someone else holds the lease, **Edit** is replaced by "Ana is editing" and her avatar.
- Saving over a file an agent changed in the meantime opens the compare view with three columns (what you started from, yours, now) and **Keep mine**, **Keep theirs**, **Merge**.
- An agent that tries to write the file while you hold the lease shows, in its step list, "Waited: Ana is editing src/cart.ts".

## 14. Copy reference

Short, plain, and the same everywhere:

| Situation | Text |
|---|---|
| Forbidden action (rare: the UI hides what you can't do) | "Needs the Approver role in shop-app." |
| Deleted while typing | "Tobi deleted this thread. Your draft is kept." |
| Host key changed | "This isn't the computer you joined. Ask Tobi for a new invite." |
| Budget reached (host's keys) | "Your daily budget in shop-app is used up. It resets at midnight, or ask Tobi to raise it." |
| Turn paused at budget (host's keys) | "Waiting: Ana's daily budget is used up" |
| Your own limit reached | "Paused · your Anthropic limit for today is used up" |
| Turn paused, its person gone | "Paused · Ana's Muon went offline at 14:02" |
| Taking over | "Continue Ana's turn on your account?" |
| No provider | "Add a provider to message agents. Your turns use your own keys." |
| Schedule waiting | "Waiting for Ana" / "Missed the 9:00 run. Ana was offline." |
| Rate limited | "Too many messages. Try again in a few seconds." |
| Invite problems | "This invite isn't valid." / "has expired." / "has been used." / "was withdrawn." |
| Plain http to a public address | "Tobi's Mac isn't reachable securely at this address." |
| Removed | "Tobi removed you from shop-app." |
| Sharing stopped | "Tobi stopped sharing shop-app." |
| Disconnected | "Tobi disconnected you." / "Disconnected from Tobi's Mac. Reconnect" |
| Company sign-in | "Sign in with Acme" / "Finish signing in in your browser." / "Signed in. You can close this tab." |
| Sign-in refused | "Your Acme account can't use Acme build server." |
| Sign-in lapsed | "Sign in again" |
| Removed at the company | "Your Acme account no longer has access to Acme build server." |

## 15. Not shown

To keep the interface quiet, these are deliberately left out: join and leave toasts (they're in Activity and the members panel), read receipts, "seen by" lists under messages, cursors following people's mouse across the window, avatars of offline people outside the members panel, and any badge or color for roles beyond the text.

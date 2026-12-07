# Joining someone's project

Someone sent you a link or a code. (With company sign-in at work, you don't need one: see [A company](/docs/multiplayer/company#for-employees).)

## Join

1. Click the `muon://join` link. Or press ⌘K, choose **Join a project…**, and paste the link, or the code with its address (`7KQ4-XM2P-9DRT-Q3VB wss://…`).
2. Read the sheet: who invited you and as what, the **Computer**, what **You can** do, and when it **Expires**.
3. Enter **Your name** and click **Join**. Nothing is sent before you do.
4. Read the six-digit code on your screen to the person who invited you. Once they let you in, the project opens.

With a code instead of a link, Muon may not be able to check the computer in advance, and says so.

## What to expect

- **Your role** decides what you can do: watch, message agents, approve commands, or invite people. See [Roles](/docs/multiplayer/roles).
- **Your turns usually use your own provider key,** while commands run on their computer. Add a provider before you send; you can watch without one. The sheet says when the host pays instead. See [Whose keys pay](/docs/multiplayer/keys).
- **You see every thread in the project,** but not the host's other projects, keys or settings. The host can read everything you send there. See [Security model](/docs/multiplayer/security).
- **The Project panel shows the host's context document and shared memory** (`MEMORY.md`), updated as they change. Admins can edit them; others read them, and can ask an agent to remember something, which waits for an approver. Nobody's private memory is used in a shared project, yours or the host's.
- **Others see which thread you're in,** never what you type. See [Presence](/docs/multiplayer/presence).

The project's tab names its computer, like `Tobi's Mac`, and says `offline` when you can't send. To leave, right-click the tab → **Leave project…**. Your queued messages are withdrawn, your running turns pause for others to continue, and your threads stay.

## If it doesn't work

| Message | Means |
|---|---|
| This invite has expired. / was already used. / was revoked. | Ask for a new one. |
| This invite isn't valid. | It was cut off or changed when it was copied. |
| You weren't let in. | They chose Deny. |
| The host didn't answer in time. | Their Mac is asleep, offline, or not reachable from your network. |
| Nobody let you in in time. Ask for a new invite. | Nobody let you in within 15 minutes of joining. |
| … is plain ws:// outside your own network. | Their Mac can't be reached securely from here. See [how to reach it](/docs/multiplayer/pair#1-make-sure-they-can-reach-you). |
| Your organization turned shared projects off on this Mac. | Your IT keeps them off. |

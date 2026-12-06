# The composer

The composer is the message box at the bottom of a thread. You start threads with it, steer agents while they work, and attach files.

## Options under the box

- **Model.** Any model from a provider you've set up. The **Smart models** switch at the foot of the list lets subagents use smaller models for simple work. See [Smart models and profiles](/docs/models/smart-models).
- **Effort.** How hard the model thinks: Low, Medium, High (the default), Extra high or Max. Higher is slower and costs more. Models that don't take an effort ignore it.
- **Permissions.** Ask, Auto-edit or Auto-allow. See [Permission modes](/docs/concepts/permissions).

All three apply to this thread only. Defaults for new threads are in **Settings → Agents + Models**.

## Sending

| Keys | Does |
|---|---|
| Return | Send |
| Shift-Return | New line |
| Option-Return | Send in the other mode (below) |
| ⌘-Option-Return | Stop the agent and send |
| ⌘-Shift-Return | Schedule the thread instead of starting it now |
| Esc | Stop the agent in front, when you're not typing |

## Messages while the agent works

You don't have to wait for a turn to end. While an agent works, a **Send** picker appears next to the send button:

- **Next step** (the default): the agent reads your message before its next step. Good for "also handle the empty state" or "stop, that's the wrong file".
- **After turn**: the message waits and starts a new turn when this one ends.
- **Stop and send**: stops the agent and sends right away.

Messages waiting to be read show above the composer. Hover one for **Interrupt now**, which stops the agent and runs that message next, **Edit** or **Cancel**.

## Attachments

Drop files onto the composer, paste them, or click the paperclip (**Attach files**). Up to 20 files and 30 MB per message.

- **Images** (PNG, JPEG, GIF, WebP, and HEIC, TIFF and others, which are converted) are scaled down to 2000 pixels on the long side.
- **PDFs** go to models that read them. Others get a short note instead.
- **Text and code files** are read as text.

Attachments are saved under plain names (letters, digits, dots, underscores and dashes), so an agent can type a name back exactly. You still see the original name.

Dragging a file from Muon's own Files panel inserts its path instead of attaching it, since the agent can read it there.

## Mentions

Type `@` to mention an [external agent](/docs/remote/external-agents). With a file open, ⌘K offers **Chat about this file** (a new thread) and **Ask this thread about this file**.

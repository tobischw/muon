# Building an extension

An extension is a folder with a manifest. A useful one can be a single JSON file and a markdown skill. This page builds one, then points to the full reference.

## A skill in an extension

Make a folder with this layout:

```text
acme.review/
  muon-extension.json
  skills/
    code-review/
      SKILL.md
```

`muon-extension.json`:

```json
{
  "$schema": "https://muon.dev/schemas/extension-v1.json",
  "manifestVersion": 1,
  "id": "acme.review",
  "version": "1.0.0",
  "engines": { "muon": ">=0.1.0" },
  "displayName": "Review",
  "description": "How our team reviews code.",
  "icon": "lucide:scan-eye",
  "categories": ["skills"],
  "contributes": {
    "skills": ["skills/code-review"]
  }
}
```

`skills/code-review/SKILL.md`, in Claude Code's skill format; `name` and `description` are both required:

```markdown
---
name: code-review
description: Review a change the way the Acme team does. Use when asked to review a diff or a branch.
---

Check tests first, then naming, then error handling. Point out at most five things, most important first.
```

## Try it

1. Open Extensions (⌘⇧X) → **More** (…) → **Link development folder…**, and pick the folder.
2. Muon checks the manifest and lists any problems on the extension's page.
3. Start a new thread. Agents now see the skill.

A linked folder reloads whenever you save. **Reload development extensions** in the same menu forces it.

The `id` is `publisher.name` in lowercase. The `muon.` publisher is reserved for built-in extensions.

## Panels and UI

Extensions can bring their own UI: dock panels, sidebar views and file previews, written as HTML pages that run in a sandboxed frame. They talk to Muon through a small API that checks the extension's declared permissions.

To look native, use Muon's design system from the SDK, served at `muon-ext://localhost/_sdk/`:

- `muon.css`: the design tokens and classes for buttons, inputs, lists, tables and the rest. It's added to your pages automatically unless the manifest sets `"styles": "none"`.
- `ui.js`: web components such as `<muon-button>` and `<muon-select>`, for any framework or none.
- `react.js`: Muon's own React components, for authors who use React.
- `muon.js` and `muon.d.ts`: the API itself, with types.

## In Muon's own UI

Without a panel, an extension can still show up where you work. Muon draws all of it, so it looks like the rest of the app.

- **Menus.** `contributes.menus` adds items to the right-click menus of threads, files, tabs and thread folders. Each runs one of the extension's commands for what you right-clicked, and only when you choose it.
- **Commands under `/`.** A prompt command with `"slash": "standup"` is offered as `/standup` in the composer, next to skills. Picking it puts its prompt in the message, to edit before sending.
- **When.** A command or menu item can say when it applies: `"when": "thread.hasBranch && !thread.archived"`. Clauses test `thread.hasBranch`, `thread.status`, `thread.archived`, `file.ext`, `file.isFolder`, `tab.kind` and `project.shared`, with `!`, `==` and `!=`, joined by `&&` and `||`.
- **Marks.** `contributes.threadMarks` declares icons the extension's code can show on a thread's row with `muon.ui.setThreadMark`, like the PR helper's "Pull request open".
- **Asking you.** `muon.ui.pick`, `confirm` and `input` show Muon's own picker and dialogs, labeled with the extension's name. Toasts can have up to two buttons, each running a command. `muon.ui.notify` sends a system notification while Muon isn't in front, with the `notifications` permission.

```json
"contributes": {
  "commands": [
    { "id": "standup", "title": "Write my standup", "prompt": "Summarize what changed today in “{{thread.title}}”.", "slash": "standup" },
    { "id": "openPr", "title": "Open PR", "prompt": "Open a pull request for this thread's work." }
  ],
  "menus": { "thread": [{ "command": "openPr", "when": "thread.hasBranch && !thread.archived" }] }
}
```

## Organizing threads

With the `threads:organize` permission, an extension can rename threads, file them in folders, pin them and move them to Done, or bring them back. It can't delete anything. It can also start threads from a branch, in a folder, in Ask or Auto-edit mode. No extension can switch an agent to Full auto.

The `muon-samples.thread-tidy` sample in the mock marketplace does all of this from a thread's menu.

## Sharing it

Pack the folder into a `.tgz` with the packer in the repository, and install it with **Install from file…**, or publish it to a marketplace:

```sh
node tools/mock-marketplace/pack.mjs acme.review
```

## Reference

- [extensions-design.md](https://github.com/tobischw/muon/blob/main/docs/extensions-design.md): the manifest, every contribution point, permissions, the host API and the SDK. Start at §18, which is what's built.
- [muon-extension.schema.json](https://github.com/tobischw/muon/blob/main/docs/schemas/muon-extension.schema.json): the manifest's JSON schema.
- [marketplace-protocol.md](https://github.com/tobischw/muon/blob/main/docs/marketplace-protocol.md): hosting a marketplace of your own.
- The sample extensions in [tools/mock-marketplace/extensions](https://github.com/tobischw/muon/tree/main/tools/mock-marketplace/extensions), and the built-in ones in [src-tauri/resources/extensions](https://github.com/tobischw/muon/tree/main/src-tauri/resources/extensions).

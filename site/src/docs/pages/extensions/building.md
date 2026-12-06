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

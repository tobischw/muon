# Skills

A skill is a folder with a `SKILL.md`: a name, a description, and the steps an agent follows when a task matches. "How we write release notes", "how to add an API route here". Muon reads Claude Code's skill format, so the skills you already have in `.claude/skills` work as they are.

## Using skills

Agents see every skill's name and description, and load one when your request matches, before they start the work. The transcript shows it as **Use skill …**. Subagents get the same skills.

To start one yourself, type `/` at the start of a line in the composer and pick it from the menu. It matches as you type, on the name first and then the description. Arrows move, Enter or Tab picks, Escape closes. The rest of your message is what the skill works on:

```text
/changelog-entry keep it to user-facing changes
```

The agent gets the skill's instructions with your message, and the transcript shows the skill as a chip. A `/` in the middle of a line, or a path like `/Users/me`, never opens the menu. It works in a thread's composer, a new thread and a new project.

## The Skills panel

Open **Skills** from the activity bar or ⌘K. It lists every skill this project's agents can use:

| Group | Folders |
|---|---|
| **This project** | `.muon/skills` and `.claude/skills` in the project |
| **Personal** | `~/.muon/skills` and `~/.claude/skills`, for every project |
| **Extensions** | skills that installed and built-in extensions add, under each extension's name |

When two skills share a name, the project's wins over yours, and yours over an extension's. The panel marks the ones that lose. An installed extension's skill that loses keeps a name of its own, like `review-kit:review`.

- **Click** a skill to read its `SKILL.md`.
- **Turn it off** in this project or everywhere, from its **…** menu. Agents that are working now stop using it at their next step.
- **New skill** (**+**): give a name and a description, and Muon writes the `SKILL.md` for you to fill in, in this project or in Personal. Or choose **Ask an agent to write it**, which starts a thread that writes it. A project skill written that way reaches the project when you merge the thread.
- **Open in editor** opens it in your Markdown editor; **Ask an agent to change it** starts a request in the new-thread composer. **Delete** works for project and personal skills; an extension's skills come and go with the extension.
- **Browse skills** opens the Marketplace, filtered to extensions that add skills.

New skills go in `.muon/skills` (or `~/.muon/skills` for Personal). Commit a project's skills to share them with your team. Changes to the folders, by you or anyone, reach agents right away: a working agent hears about them at its next step.

In a [shared project](/docs/multiplayer/sharing), agents use the project's skills and the host's extension skills, never anyone's personal skills. Your personal skills show as **Not used in shared turns**.

## Writing a skill

```markdown
---
name: release-notes
description: Draft release notes from the commits since the last tag. Use when asked for release notes or a changelog entry.
---

# Release notes

1. Find the range: the latest tag to HEAD.
2. Group what users notice: new, changed, fixed.
3. One plain line per item.
```

The description decides when agents use the skill, so say what it does and when, most important first. Use lowercase letters, digits and hyphens for the name.

A skill can bundle files next to its `SKILL.md`, like a template or a script. Agents read them from the skill's folder, and run scripts as they run any command, under your [permission mode](/docs/concepts/permissions).

Some of Claude Code's optional fields work here too:

- `argument-hint: "[version]"` shows what to type after `/name`.
- `disable-model-invocation: true` means only you start the skill, with `/name`.
- `user-invocable: false` keeps it out of the `/` menu.
- `when_to_use` adds to the description.
- `$ARGUMENTS` in the instructions becomes what you typed after `/name`.

Muon ignores `allowed-tools`: your permission mode and saved rules decide what agents may do, and a skill can't change them.

## Sharing skills as a skill pack

To share skills beyond one repository, publish them as a **skill pack**: an extension that only adds skills. Put each skill in its own folder inside one folder, then:

```sh
node tools/mock-marketplace/pack.mjs --skills ./team-skills --id acme.team-skills --out my-marketplace
```

It writes the pack's `muon-extension.json` and a README listing the skills, then packs it for a marketplace. `node tools/marketplace/cli.mjs publish --skills ./team-skills --id acme.team-skills` publishes it to a running local marketplace instead.

People see the skills in the Marketplace before installing. Installing asks first, as for any [extension](/docs/extensions/installing). Skills are instructions, so they're low risk, but when a skill brings scripts, the dialog says "Includes scripts the agent can run".

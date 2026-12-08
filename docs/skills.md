# Skills

A skill is a folder with a `SKILL.md`: a name, a description, and instructions an agent follows when a task matches. Muon reads Claude Code's skill format, so skills you already have work as they are.

This guide covers using skills, writing them, and sharing them as a skill pack. The format's edges (which frontmatter fields do what here) are in [Writing a skill](#writing-a-skill).

## Where skills come from

Muon looks in these folders, highest precedence first:

| Where | Folder | Shown in the Skills panel as |
|---|---|---|
| The project | `.muon/skills/<name>/`, then `.claude/skills/<name>/` | This project |
| You | `~/.muon/skills/<name>/`, then `~/.claude/skills/<name>/` | Personal |
| Installed extensions | each extension's `contributes.skills` | Extensions, under the extension's name |
| Built-in extensions | the same, for `muon.*` extensions | Extensions |

An agent working in a thread reads its own worktree's project folders before the project's checkout. So a skill you just made in the checkout reaches new threads before you commit it, and a thread that edits a skill on its branch uses its own version.

**When two skills share a name**, the higher one wins and agents never see the other. An installed extension's skill that loses keeps a name of its own, `<extension>:<skill>` (for example `review-kit:review`); a built-in one is just replaced, so your own `web-ui` replaces the bundled `web-ui`. The Skills panel lists the losers too, each marked with the skill that wins.

This order differs from Claude Code's, where personal skills beat project ones. In Muon the project wins, as the more specific of the two, as it does for instructions.

## Using skills

Agents get the list of skills (name and description) in their instructions and load one with the `skill` tool when a task matches, before starting the work. You see the call in the transcript as "Use skill …". Subagents get the same skills.

**Start one yourself** by typing `/` at the start of a line in the composer. The menu lists the skills you can start, matched on name first and then description; arrows move, Enter or Tab picks, Escape closes. Picking one puts `/name` in the message, and the rest of the message is its input:

```text
/changelog-entry keep it to user-facing changes
```

When you send it, the agent gets the skill's instructions with your message and follows them for this request, the way Claude Code runs `/name`. The transcript shows the skill as a chip. A `/` inside a line, or a path like `/Users/me`, never opens the menu.

### The Skills panel

Open **Skills** from the activity bar or ⌘K. It lists every skill the active project's agents can use, grouped as This project, Personal and Extensions, with each one's description and folder. Click a skill to read its `SKILL.md`.

- **Turn off in this project** or **Turn off everywhere**, from a skill's menu (its **…** button or a right-click). Agents running now stop being offered it at their next step. Turning a name off doesn't hand it to the skill it shadowed. A skill that's off, overridden by another of the same name, or (in a shared project) personal says so under its folder.
- **New skill** (**+**): a name and a description scaffold a `SKILL.md` in this project or in Personal, which opens for you to fill in. **Ask an agent to write it** starts a thread that writes it instead: a project skill on the thread's branch, which reaches the project when you merge it; a personal one in `~/.muon/skills`, which the agent writes with a shell command Muon asks you about first.
- **Open in editor** opens `SKILL.md` in the app your Mac edits Markdown with. **Ask an agent to change it** puts a request in the new-thread composer for you to finish. **Delete** removes a project or personal skill's folder. An extension's skills come and go with the extension.
- **Browse skills** opens the Marketplace filtered to extensions that add skills.

New skills go into `.muon/skills/<name>/` in the project's checkout, or `~/.muon/skills/<name>/` for Personal. Muon reads Claude Code's folders but writes its own, so it never edits another tool's setup; `.muon/skills` also wins over `.claude/skills` here, so the skill you made is the one used. The format is the same, so moving the folder to `.claude/skills` shares it with Claude Code. A project skill is part of the repository: commit it to share it with your team.

### Turning skills on and off

The panel stores two settings in `~/.muon/settings.json`, which you can also edit by hand:

| Setting | What it holds |
|---|---|
| `skills.disabled` | Skill names agents don't get in any project. |
| `skills.disabledInProjects` | Project ids to lists of skill names agents don't get there, e.g. `{ "p_123": ["deploy"] }`. |

Names are the ones agents see, so `review-kit:review` turns off only the renamed one.

### When skills change

Muon watches the skill folders. A skill added, edited, removed or turned off (or one that came with an extension) reaches every running agent at its next step, as a note listing what changed. The agent's instructions themselves never change mid-thread, so prompt caching keeps working; the note and the `skill` tool carry the news.

### Shared projects

In a [shared project](multiplayer/protocol.md) the agents work for several people, so they use the project's skills and the host's extension skills only, never anyone's personal skills, the host's included. That matches private memory. A member's Skills panel lists the host's skills (members read them with `projectSkills`) and shows their own personal skills as "Not used in shared turns".

## Writing a skill

```text
.muon/skills/release-notes/
  SKILL.md
  template.md          # optional: files the instructions mention
  scripts/collect.sh   # optional: scripts the agent can run
```

```markdown
---
name: release-notes
description: Draft release notes from the commits since the last tag. Use when asked for release notes or a changelog entry.
---

# Release notes

1. Find the range: the latest tag to HEAD.
2. …
```

The description decides when agents load the skill: say what it does and when to use it, the key use first. A new skill's name uses lowercase letters, digits and hyphens.

### Frontmatter

| Field | In Muon |
|---|---|
| `name` | The skill's name; the folder's name when absent. Extensions' skills must have one. |
| `description` | Shown to agents and in the panel. Required in extensions. |
| `when_to_use` | Appended to the description agents see. |
| `argument-hint` | Shown after the name in the `/` menu, e.g. `[issue-number]`. |
| `disable-model-invocation: true` | Only you start it, with `/name`; agents aren't told about it and can't load it on their own. |
| `user-invocable: false` | Left out of the `/` menu, and typing `/name` doesn't start it; agents still load it. |
| `allowed-tools`, `disallowed-tools` | Ignored. Muon's permission mode and your saved rules decide what an agent may do, and a skill can't widen them. |
| `model`, `effort`, `context: fork`, `agent`, `hooks`, `paths`, `shell`, `arguments` | Ignored. A skill runs in the agent that loads it, on its model. |
| `license`, `metadata`, `compatibility` | Accepted, not used. |

Blocks (`description: >-` or `|`) and quoted values read as YAML reads them. Unknown fields are ignored.

### Arguments and paths

When you start a skill with `/name`, its instructions get Claude Code's substitutions before the agent reads them:

| In SKILL.md | Becomes |
|---|---|
| `$ARGUMENTS` | Everything after `/name` in the message. |
| `$ARGUMENTS[0]`, `$0`, `$1`, … | One word of it, counting from 0, split as a shell splits (quotes group). |
| `${CLAUDE_SKILL_DIR}` | The skill's folder, also when an agent loads the skill itself. |
| `\$` | A literal `$`. |

`` !`command` `` blocks aren't run: they would run before any permission check. Ask the agent to run the command instead.

### Files and scripts

The `skill` tool returns the skill's folder and its files with the instructions. The agent reads a supporting file with the tool's `file` argument (`skill(name: "release-notes", file: "template.md")`) and runs a script with `bash` from the folder, under the thread's permission mode like any other command. Refer to bundled files by relative path, or with `${CLAUDE_SKILL_DIR}`.

## Sharing skills

**In a project**: commit `.muon/skills` (or `.claude/skills`). Everyone who opens the repository gets the skills.

**As a skill pack**: an extension with only `contributes.skills`, installed from a marketplace or a folder like any extension. Make one from a folder of skill folders:

```sh
node tools/mock-marketplace/pack.mjs --skills ./team-skills --id acme.team-skills --out my-marketplace
# or, to a running local marketplace (pnpm marketplace):
node tools/marketplace/cli.mjs publish --skills ./team-skills --id acme.team-skills
```

The folder holds one folder per skill, each with a `SKILL.md` (directly, or under `skills/` as in a Claude Code plugin). The packer writes `team-skills/muon-extension.json`, with the category `skills` and the skills listed, and a README with a table of them unless you have one, then packs it. Packing again keeps what you changed in the manifest and updates the skill list; `--version`, `--name`, `--description` and `--publisher` set those fields. Every `SKILL.md` needs a `name` and a `description`, and no two may share a name.

A marketplace lists each version's skills (marketplace protocol 1.2, `skills`), so the Extensions view shows them before you install. Installing goes through the usual consent dialog. Skills are instructions, so they're listed as such; when a skill folder holds scripts (a file with a script's extension, like `.sh` or `.py`, or an executable file), the dialog adds "Includes scripts the agent can run" under running code. `tools/mock-marketplace/extensions/muon-samples.release-kit@1.0.0/` is a sample pack with scripts.

## Reference

- Discovery, frontmatter and `/name`: `crates/muon-harness/src/skills.rs` and `skills/`.
- Listing, creating, turning off and watching: `crates/muon-core/src/engine/skills.rs`; the settings are in `preferences.rs`.
- The `skill` tool: `crates/muon-harness/src/tools/skill.rs`.
- The marketplace field and the packer: [marketplace-protocol.md](marketplace-protocol.md) §3.3–§3.4, `tools/mock-marketplace/lib/skill-pack.mjs`.
- Consent: `skills:scripts` in [extensions-design.md](extensions-design.md) §18.

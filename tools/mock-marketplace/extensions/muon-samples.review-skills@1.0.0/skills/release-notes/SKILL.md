---
name: release-notes
description: Draft release notes from the commits and merged changes since the last tag. Use when asked for release notes, a changelog entry or "what changed since vX".
---

# Release notes

1. Find the range: the latest tag (`git describe --tags --abbrev=0`) to `HEAD`, unless the user names one.
2. Read `git log --no-merges --format='%h %s%n%b' <range>` and, for anything unclear, the diff of that commit.
3. Group by what users notice, not by commit:
   - **New**: features someone can now use.
   - **Changed**: behavior that works differently, including defaults.
   - **Fixed**: bugs, described by the symptom ("Saving no longer drops the last line"), not the cause.
   - **Breaking**: anything that needs action on upgrade, with the action.
   Leave out refactors, CI, dependency bumps and test changes unless they affect users.
4. One line per item, in plain words, with one verb tense throughout. Link issue or PR numbers when the commits have them.
5. If the project has a `CHANGELOG.md`, match its format and put the entry at the top.

## Summary widget

After drafting, show a summary card so the user sees the size of the release at a glance. Read the template with `skill(name: "release-notes", file: "widgets/summary.json")`, fill in the counts and version, and pass it to `show_widget`.

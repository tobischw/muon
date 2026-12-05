---
name: changelog-entry
description: Write a CHANGELOG.md entry for the current changes in Keep a Changelog style. Use when the user asks for a changelog entry or release notes for unreleased work.
---

# Changelog entry

1. Find the changelog (`CHANGELOG.md`, `CHANGES.md` or `HISTORY.md` at the repository root). Match its existing style exactly; the rules below are for a new file.
2. Read what changed: `git diff` for uncommitted work, or `git log --oneline <last-tag>..HEAD` and the diffs it names.
3. Under `## [Unreleased]`, group entries as `### Added`, `### Changed`, `### Fixed`, `### Removed`. One line per user-visible change, written for the people who use the project, not for its developers. Leave out refactors and test-only changes.
4. Link issue or PR numbers when the commits mention them.

---
name: changelog-entry
description: Add this branch's changes to CHANGELOG.md under Unreleased, in the file's own style.
when_to_use: When the user asks to update the changelog, or before merging a branch that changes what users see.
---

# Changelog entry

1. List what the branch changed: `bash ${CLAUDE_SKILL_DIR}/scripts/branch-commits.sh` prints the commits that aren't on the default branch yet.
2. Read the diff of anything the messages don't explain.
3. Write one line per change people would notice, by symptom or outcome, not by file. Skip refactors, tests and CI.
4. Put the lines under "Unreleased" in `CHANGELOG.md`, grouped the way the file already groups (for example Added, Changed, Fixed). Create the section if it's missing; don't create the file if the project has none, say so instead.

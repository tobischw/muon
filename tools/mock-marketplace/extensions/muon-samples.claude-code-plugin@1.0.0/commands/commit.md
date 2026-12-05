---
description: Commit the current changes with a clear message
argument-hint: [extra context for the message]
---

Commit the current changes.

1. Run `git status` and `git diff` (and `git diff --staged`) to see everything that changed.
2. Stage only what belongs together. If the changes cover unrelated things, make one commit per thing.
3. Write the message: a subject in the imperative, under 72 characters, then a blank line and a short body explaining why, if it isn't obvious.
4. Never use `--no-verify`. If a pre-commit hook fails, fix what it reports and commit again.

Extra context from the user: $ARGUMENTS

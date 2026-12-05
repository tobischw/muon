# Review skills

Three skills agents load when the task calls for them:

- **code-review**: reviews a branch or diff for correctness, security and missing tests, and reports findings with `path:line`.
- **write-tests**: writes focused tests in the project's existing style.
- **release-notes**: drafts release notes since the last tag and shows a summary card (a widget template in `skills/release-notes/widgets/summary.json`).

## Try it

1. Install **Review skills**.
2. In a thread on a branch with changes, type "Review this branch".
3. The agent loads `code-review` (you'll see the skill call in the transcript) and reports findings.

Try "Write release notes since the last tag" for the summary card.

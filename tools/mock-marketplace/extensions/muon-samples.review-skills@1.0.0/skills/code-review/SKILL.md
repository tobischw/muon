---
name: code-review
description: Review a branch or diff for correctness bugs, risky changes and missing tests. Use when asked to review code, a PR or "this branch".
---

# Code review

Review what changed, not the whole codebase.

1. Find the diff. On a thread branch: `git diff $(git merge-base HEAD origin/HEAD 2>/dev/null || git merge-base HEAD main)...HEAD`. Otherwise use what the user pointed at.
2. Read every changed file around the change, not only the hunk. Follow calls into code the change relies on.
3. Look for, in this order:
   - **Correctness**: wrong conditions, off-by-one, unhandled errors or `None`, races, resources not released, behavior that changed for existing callers.
   - **Security**: untrusted input reaching a shell, SQL, a path or HTML; secrets in code or logs; permissions loosened.
   - **Data**: migrations that lose data, formats that old readers can't parse.
   - **Tests**: changed behavior without a test that would fail before the change.
   - **Clarity**: only where a reader would misunderstand the code. Skip style nits a formatter would fix.
4. Check each finding before reporting it: run the test, read the caller, or build a minimal case. Drop what you can't support.

## Report

One list, most serious first. For each finding:

- `path:line`, one sentence saying what goes wrong and when.
- Why you believe it (the input or path that triggers it).
- The smallest fix.

End with what you didn't check. Don't restate the diff, and don't praise.

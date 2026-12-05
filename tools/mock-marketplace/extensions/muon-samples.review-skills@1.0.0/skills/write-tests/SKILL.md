---
name: write-tests
description: Write focused tests for new or changed behavior, in the project's own test style. Use when asked to add tests, raise coverage, or prove a fix.
---

# Write tests

1. **Learn the project's style first.** Find existing tests next to the code (`*_test.go`, `tests/`, `*.test.ts`, `#[cfg(test)] mod tests`). Use the same framework, helpers, fixture style and naming. Don't add a test dependency the project doesn't already use.
2. **Decide what to prove.** List the behaviors: the normal case, each boundary (empty, one, many, limits), each error path, and the bug being fixed if there is one. One behavior per test.
3. **Write the failing test first** when fixing a bug, and run it to see it fail for the right reason.
4. **Keep tests honest:**
   - Assert on outcomes the caller can see, not on private details.
   - No sleeps; wait on a condition or use the framework's fake clock.
   - Temporary directories, not the real home or repo.
   - Names that read as a sentence: `rejects_paths_outside_the_root`.
5. **Run the whole affected suite**, not only the new tests, and fix what you broke.

Report which behaviors are now covered and which aren't (and why).

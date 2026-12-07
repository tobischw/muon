---
name: bump-version
description: Bump the project's version everywhere it's written, and start the changelog section for it.
argument-hint: "[major|minor|patch|<version>]"
disable-model-invocation: true
---

# Bump version

The user starts this with `/bump-version`, followed by `major`, `minor`, `patch` or an exact version: $ARGUMENTS

1. Find every file that holds the version: run `bash ${CLAUDE_SKILL_DIR}/scripts/find-versions.sh` from the project's root. It lists `path: version` lines.
2. If they don't agree, stop and say which files differ.
3. Work out the new version from the current one (semver; `patch` when nothing is given). Keep any prefix like `v`.
4. Change each file's version, and nothing else in it. Update lock files only with the project's own tool (`cargo update -p <crate> --offline`, `pnpm install --lockfile-only`).
5. If there's a `CHANGELOG.md`, add a heading for the new version above the previous one, moving anything under "Unreleased" into it.
6. Report the old and new version and the files you changed. Don't tag or push.

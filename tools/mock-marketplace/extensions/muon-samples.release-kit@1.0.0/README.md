# Release kit

A skill pack: three skills for the work around a release, made with `pack.mjs --skills`.

| Skill | What it does |
|---|---|
| `/bump-version` | Bumps the version in `package.json`, `Cargo.toml` or `pyproject.toml` and starts the changelog section. Only you start it: it has `disable-model-invocation`. |
| `/changelog-entry` | Adds the branch's changes to `CHANGELOG.md` under Unreleased. |
| `/pr-description` | Writes a pull request title and description from the branch. |

`bump-version` and `changelog-entry` bundle small shell scripts (`scripts/`), so installing asks you about "scripts the agent can run".

## Try it

1. Install **Release kit**. The consent dialog lists its skills and the scripts.
2. In a thread on a branch with changes, type `/` and pick `changelog-entry`, or ask "Update the changelog for this branch".
3. Type `/bump-version minor` to bump the version; the agent runs `scripts/find-versions.sh` first.

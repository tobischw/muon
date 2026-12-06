# Releasing Muon

Muon updates itself with `tauri-plugin-updater`. The app reads
`https://github.com/tobischw/muon/releases/latest/download/latest.json` (the `plugins.updater.endpoints`
entry in `src-tauri/tauri.conf.json`). If that file names a newer version, the app downloads the bundle
it points to. It installs the bundle only after the bundle's signature verifies against
`plugins.updater.pubkey`. A release therefore needs three things: a signed bundle, its `.sig`, and a
`latest.json` that names both.

## The signing key

The updater key is a minisign keypair, separate from any Apple code-signing certificate.

- The public key is in `tauri.conf.json` (`plugins.updater.pubkey`).
- The private key is on the maintainer's machine at `~/.tauri/muon.key`, and in CI as a repository secret.
  It must never be committed.

If the private key is lost, installed copies can't verify anything newer. To start over, generate a new
pair with `pnpm tauri signer generate -w ~/.tauri/muon.key` and ship the new public key in a release
signed with the old key. Users who don't take that release must download the new version by hand.

## Building signed artifacts

`bundle.createUpdaterArtifacts` is on, so `tauri build` also writes the updater bundle and its signature.
The build fails unless it has the key:

```sh
export TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/muon.key)"   # or the path to the file
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""                  # the key's password; empty if it has none
pnpm tauri build --target aarch64-apple-darwin
```

The build writes these files to `target/aarch64-apple-darwin/release/bundle/`:

- `dmg/Muon_<version>_aarch64.dmg`: the download for new users.
- `macos/Muon.app.tar.gz`: the updater bundle.
- `macos/Muon.app.tar.gz.sig`: its signature.

The `.dmg` window shows `src-tauri/dmg/background.tiff`, with the app and Applications icons at the
positions in `bundle.macOS.dmg` (`tauri.conf.json`). `pnpm brand:dmg` regenerates the background from
`tools/brand/dmg.ts`; if you move the icons, change both files. Tauri applies this layout through
Finder, and skips it when `CI` is set unless `TAURI_BUNDLER_DMG_IGNORE_CI=true`. The release workflow
sets it.

Bump `version` in `package.json` before building; `tauri.conf.json` reads it from there. The updater
compares that version, as semver, with the one in `latest.json`.

## latest.json

```json
{
  "version": "0.2.0",
  "notes": "- Threads start faster\n- Fixed the diff view on wide screens",
  "pub_date": "2026-12-05T12:00:00Z",
  "platforms": {
    "darwin-aarch64": {
      "signature": "<contents of Muon.app.tar.gz.sig>",
      "url": "https://github.com/tobischw/muon/releases/download/v0.2.0/Muon_aarch64.app.tar.gz"
    }
  }
}
```

- `notes` is Markdown. The app shows it in the update popover and cuts it to a few lines, so put the
  important changes first.
- `signature` is the text of the `.sig` file, not a path or URL.
- `url` is wherever the `.app.tar.gz` was uploaded. The workflow uploads it as
  `Muon_aarch64.app.tar.gz`.
- Intel Macs need a `darwin-x86_64` entry built with `--target x86_64-apple-darwin` (add it to the
  workflow's matrix). Without that entry, Intel copies are told the platform isn't in the release.

## Publishing on GitHub

`.github/workflows/release.yml` does all of this when a version tag is pushed. Bump the version,
commit, then tag that commit:

```sh
npm version 0.2.0 --no-git-tag-version      # writes package.json
git commit -am "Muon 0.2.0"
git tag -a v0.2.0 -m "Muon 0.2.0" -m "- Threads start faster
- Fixed the diff view on wide screens"
git push origin main v0.2.0
```

The tag message after the first line becomes the release notes. The workflow checks that the tag
matches `package.json`, then builds, signs and **publishes** a release holding the `.dmg`, the
`.app.tar.gz` and its `.sig`, and `latest.json`. Installed copies pick it up at their next check
(on launch, then every 4 hours). `releases/latest/download/latest.json` serves the newest published
release that isn't marked as a pre-release; to hold a release back, mark it as a pre-release or
delete it on GitHub before anyone checks.

`.github/workflows/ci.yml` runs the type check, tests, builds and clippy on every push to `main` and
every pull request.

The release job runs in the protected `release` environment: only `v*` tags reach it, and GitHub
waits for a maintainer to approve the run (the run's page → **Review deployments** → Approve) before
the job starts and can read the key. A ruleset (**Release tags**) lets only admins create, move or
delete `v*` tags.

The workflow needs these secrets in the `release` environment (not repository secrets):

- `TAURI_SIGNING_PRIVATE_KEY`: the contents of `~/.tauri/muon.key`.
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: the key's password. Leave it empty if the key has none.

Without the workflow, build as above. Then create a release tagged `v<version>` and upload the three
bundle files and a hand-written `latest.json` (named exactly that). Publish the release.

The landing site's download link (`DOWNLOAD_URL` in `site/src/content.ts`) can point at the same
release: `https://github.com/tobischw/muon/releases/latest/download/Muon_<version>_aarch64.dmg`.

## Runner binaries

The same tag also builds `muon-runner` and `muon-relay` (docs/remote-runners.md) and attaches them
to the release:

- `muon-runner-aarch64-apple-darwin.tar.gz`, `muon-runner-x86_64-unknown-linux-gnu.tar.gz` and
  `muon-runner-aarch64-unknown-linux-gnu.tar.gz`. Each holds `bin/muon-runner`, `bin/muon-relay` and
  `share/muon-runner/extensions/` (the extensions bundled with the app, which the runner needs for its
  providers). `scripts/package-runner.sh` makes them.
- `SHA256SUMS`, over those tarballs.
- `install-runner.sh`, which downloads the tarball for the machine it runs on, checks it against
  `SHA256SUMS` and installs into `~/.local` (or `--prefix`). It never uses sudo.

The names have no version in them, so `releases/latest/download/<name>` always serves the newest.

In `release.yml`, the `runners` job builds each target on a native runner (`macos-latest`,
`ubuntu-22.04`, `ubuntu-22.04-arm`) with a read-only token and no secrets, and hands the tarballs on as
artifacts. Ubuntu 22.04's glibc (2.35) is the oldest the Linux binaries need, so they run on Debian 12,
Ubuntu 22.04 and newer. The `runner-release` job writes `SHA256SUMS` and uploads everything to the release the
`build` job created. It also runs in the `release` environment, so a release asks for **two
approvals**: one for `build` when the run starts, and one for `runner-release` once the builds finish.
Until the second is approved, the release has the app but no runner files, and `install-runner.sh`
from `latest` fails with "couldn't download". Approve both together, or expect that gap.

`SHA256SUMS` catches a broken or swapped download, not a compromised release: it's published from the
same place as the tarballs. The runner binaries aren't code-signed or notarized; on macOS,
`install-runner.sh` copies files with `curl`, which doesn't set the quarantine flag, so Gatekeeper
doesn't block them.

CI's `runner-linux` job builds and tests the runner on both Linux architectures, packages the debug
build and runs `scripts/install-runner.test.sh` (the installer against a fake release), so the Linux
targets don't rot between releases.

A `Dockerfile` at the repository root builds a runner image (non-root, with git). No image is
published: pushing one would need registry credentials in the release workflow.

## Trying an update locally

Dev builds don't check automatically, but **Settings → Updates → Check now** works in any build, and
debug builds accept plain-HTTP endpoints:

```sh
mkdir -p /tmp/muon-update && cd /tmp/muon-update
cat > latest.json <<'JSON'
{ "version": "9.9.9", "notes": "- Test release", "platforms": {
  "darwin-aarch64": { "signature": "x", "url": "http://127.0.0.1:8765/Muon.app.tar.gz" } } }
JSON
python3 -m http.server 8765 --bind 127.0.0.1 &
pnpm tauri dev --config '{"plugins":{"updater":{"endpoints":["http://127.0.0.1:8765/latest.json"]}}}'
```

"Check now" finds 9.9.9 and the title bar shows **Update**. The download then fails because there is
no bundle and the signature is fake, and Settings says so. To test the download as well, sign a real
`Muon.app.tar.gz` with
`pnpm tauri signer sign -f ~/.tauri/muon.key -p "" Muon.app.tar.gz` and paste the `.sig` contents into
`signature`. Installing from a dev build replaces the app bundle at the running binary's path, so test
the install itself with a release build.

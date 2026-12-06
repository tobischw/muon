#!/bin/sh
# Packs a built muon-runner and muon-relay for one target into the tarball the release attaches
# and install-runner.sh unpacks (docs/remote-runners.md):
#
#   muon-runner-<target>/bin/muon-runner
#   muon-runner-<target>/bin/muon-relay
#   muon-runner-<target>/share/muon-runner/extensions/   the extensions bundled with the app
#
# The runner looks for its bundled extensions (built-in providers among them) at
# <exe dir>/../share/muon-runner/extensions, so the layout is the same wherever it's unpacked.
#
# usage: scripts/package-runner.sh <target> <outdir> [<binaries dir>]
# <binaries dir> defaults to target/<target>/release, where `cargo build --release --target` puts them.
set -eu

if [ $# -lt 2 ]; then
  echo "usage: $0 <target> <outdir> [<binaries dir>]" >&2
  exit 2
fi
target=$1
outdir=$2
root=$(cd "$(dirname "$0")/.." && pwd)
bins=${3:-"$root/target/$target/release"}
name="muon-runner-$target"

for bin in muon-runner muon-relay; do
  if [ ! -x "$bins/$bin" ]; then
    echo "error: $bins/$bin isn't built" >&2
    exit 1
  fi
done

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/$name/bin" "$stage/$name/share/muon-runner"
cp "$bins/muon-runner" "$bins/muon-relay" "$stage/$name/bin/"
cp -R "$root/src-tauri/resources/extensions" "$stage/$name/share/muon-runner/extensions"

mkdir -p "$outdir"
outdir=$(cd "$outdir" && pwd)
# COPYFILE_DISABLE keeps macOS tar from adding ._ files for extended attributes.
(cd "$stage" && COPYFILE_DISABLE=1 tar -czf "$outdir/$name.tar.gz" "$name")
echo "$outdir/$name.tar.gz"

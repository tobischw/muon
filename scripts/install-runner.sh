#!/bin/sh
# Installs muon-runner and muon-relay from a Muon release (docs/remote-runners.md).
#
#   curl -fsSL https://github.com/tobischw/muon/releases/latest/download/install-runner.sh -o install-runner.sh
#   sh install-runner.sh [--prefix DIR] [--version vX.Y.Z]
#
# It downloads the tarball for this OS and architecture, checks it against the release's
# SHA256SUMS, and installs into a prefix you own (~/.local by default):
#   <prefix>/bin/muon-runner, <prefix>/bin/muon-relay
#   <prefix>/share/muon-runner/extensions/   the extensions bundled with the app
# It never uses sudo and never runs anything it downloads.
set -eu

releases=${MUON_RUNNER_RELEASES:-https://github.com/tobischw/muon/releases}
prefix="$HOME/.local"
version=""

usage() {
  cat <<USAGE
usage: sh install-runner.sh [--prefix DIR] [--version vX.Y.Z]

  --prefix DIR       install into DIR/bin and DIR/share/muon-runner (default: \$HOME/.local)
  --version vX.Y.Z   a release tag (default: the latest release)
  -h, --help         show this

MUON_RUNNER_RELEASES overrides where releases are downloaded from
(default: https://github.com/tobischw/muon/releases).
USAGE
}

fail() {
  echo "install-runner: $*" >&2
  exit 1
}

while [ $# -gt 0 ]; do
  case $1 in
    --prefix)
      [ $# -ge 2 ] || fail "--prefix needs a folder"
      prefix=$2
      shift 2
      ;;
    --version)
      [ $# -ge 2 ] || fail "--version needs a tag, such as v0.2.0"
      version=$2
      shift 2
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      usage >&2
      exit 2
      ;;
  esac
done

# The release builds these three; anything else has no tarball to download.
os=$(uname -s)
arch=$(uname -m)
case "$os/$arch" in
  Darwin/arm64 | Darwin/aarch64) target=aarch64-apple-darwin ;;
  Darwin/*) fail "muon-runner is built for Apple silicon Macs only; Intel Macs ($arch) aren't built yet." ;;
  Linux/x86_64 | Linux/amd64) target=x86_64-unknown-linux-gnu ;;
  Linux/aarch64 | Linux/arm64) target=aarch64-unknown-linux-gnu ;;
  Linux/*) fail "muon-runner isn't built for Linux on $arch; x86_64 and aarch64 are." ;;
  *) fail "muon-runner isn't built for $os; it runs on macOS (Apple silicon) and Linux." ;;
esac
tarball="muon-runner-$target.tar.gz"

if [ -n "$version" ]; then
  base="$releases/download/$version"
else
  base="$releases/latest/download"
fi

download() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$1" -o "$2"
  elif command -v wget >/dev/null 2>&1; then
    wget -q "$1" -O "$2"
  else
    fail "needs curl or wget to download"
  fi
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d ' ' -f 1
  else
    fail "needs sha256sum or shasum to check the download"
  fi
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
trap 'exit 130' INT TERM

echo "Downloading $tarball from $base"
download "$base/$tarball" "$work/$tarball" || fail "couldn't download $base/$tarball"
download "$base/SHA256SUMS" "$work/SHA256SUMS" || fail "couldn't download $base/SHA256SUMS"

# Nothing is unpacked, let alone installed, before the checksum matches.
expected=$(awk -v f="$tarball" '$2 == f || $2 == "*" f { print $1 }' "$work/SHA256SUMS")
[ -n "$expected" ] || fail "SHA256SUMS has no entry for $tarball; not installing"
actual=$(sha256 "$work/$tarball")
[ "$expected" = "$actual" ] || fail "$tarball doesn't match SHA256SUMS (expected $expected, got $actual); not installing"

mkdir "$work/unpacked"
tar -xzf "$work/$tarball" -C "$work/unpacked"
unpacked="$work/unpacked/muon-runner-$target"
[ -x "$unpacked/bin/muon-runner" ] || fail "$tarball doesn't hold bin/muon-runner"

mkdir -p "$prefix/bin" "$prefix/share/muon-runner"
for bin in "$unpacked"/bin/*; do
  # Copy, then rename: a runner that's running keeps its old file until it restarts.
  name=$(basename "$bin")
  cp "$bin" "$prefix/bin/.$name.new"
  chmod 755 "$prefix/bin/.$name.new"
  mv -f "$prefix/bin/.$name.new" "$prefix/bin/$name"
done
# The extensions go with the binary of the same release: replace them as a whole.
rm -rf "$prefix/share/muon-runner/extensions"
cp -R "$unpacked/share/muon-runner/extensions" "$prefix/share/muon-runner/extensions"

echo "Installed muon-runner and muon-relay in $prefix/bin"
case ":$PATH:" in
  *":$prefix/bin:"*) run="muon-runner" ;;
  *)
    echo "$prefix/bin isn't on your PATH. Add it to your shell's profile:"
    echo "  export PATH=\"$prefix/bin:\$PATH\""
    run="$prefix/bin/muon-runner"
    ;;
esac
echo
echo "Next: $run up"

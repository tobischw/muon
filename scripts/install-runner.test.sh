#!/bin/sh
# Tests install-runner.sh against a fake release in a temporary folder: which tarball it picks for
# each OS and architecture, and that a tampered tarball or a missing checksum installs nothing.
# A fake `uname` first on PATH plays the machine; MUON_RUNNER_RELEASES points at the fake release.
#
# usage: sh scripts/install-runner.test.sh
set -eu

script="$(cd "$(dirname "$0")" && pwd)/install-runner.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0

ok() { echo "ok - $1"; }
not_ok() {
  echo "not ok - $1" >&2
  failures=$((failures + 1))
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  else
    shasum -a 256 "$1" | cut -d ' ' -f 1
  fi
}

# A tarball per target whose "binaries" print the target they were built for.
release="$work/release/latest/download"
mkdir -p "$release"
for target in aarch64-apple-darwin x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu; do
  dir="$work/stage/muon-runner-$target"
  mkdir -p "$dir/bin" "$dir/share/muon-runner/extensions/muon.providers"
  for bin in muon-runner muon-relay; do
    printf '#!/bin/sh\necho %s %s\n' "$bin" "$target" >"$dir/bin/$bin"
    chmod +x "$dir/bin/$bin"
  done
  echo '{}' >"$dir/share/muon-runner/extensions/muon.providers/muon-extension.json"
  (cd "$work/stage" && tar -czf "$release/muon-runner-$target.tar.gz" "muon-runner-$target")
  echo "$(sha256 "$release/muon-runner-$target.tar.gz")  muon-runner-$target.tar.gz" >>"$release/SHA256SUMS"
done

# The fake machine: `uname -s` answers $FAKE_OS, `uname -m` $FAKE_ARCH.
mkdir -p "$work/fakebin"
cat >"$work/fakebin/uname" <<'UNAME'
#!/bin/sh
case ${1:-} in
  -m) echo "$FAKE_ARCH" ;;
  *) echo "$FAKE_OS" ;;
esac
UNAME
chmod +x "$work/fakebin/uname"

# Runs the installer as $1/$2 into prefix $3, from release $4; its output goes to $work/out.
install_as() {
  FAKE_OS=$1 FAKE_ARCH=$2 PATH="$work/fakebin:$PATH" MUON_RUNNER_RELEASES="file://$4" \
    sh "$script" --prefix "$3" >"$work/out" 2>&1
}

for case in "Darwin arm64 aarch64-apple-darwin" "Linux x86_64 x86_64-unknown-linux-gnu" \
  "Linux aarch64 aarch64-unknown-linux-gnu" "Linux arm64 aarch64-unknown-linux-gnu"; do
  set -- $case
  prefix="$work/prefix-$1-$2"
  if install_as "$1" "$2" "$prefix" "$work/release" &&
    [ "$("$prefix/bin/muon-runner")" = "muon-runner $3" ] &&
    [ "$("$prefix/bin/muon-relay")" = "muon-relay $3" ] &&
    [ -f "$prefix/share/muon-runner/extensions/muon.providers/muon-extension.json" ] &&
    grep -q "muon-runner up" "$work/out"; then
    ok "$1 $2 installs $3"
  else
    not_ok "$1 $2 installs $3"
    cat "$work/out" >&2
  fi
done

# Installing again replaces the extensions as a whole.
prefix="$work/prefix-Darwin-arm64"
touch "$prefix/share/muon-runner/extensions/stale"
if install_as Darwin arm64 "$prefix" "$work/release" && [ ! -e "$prefix/share/muon-runner/extensions/stale" ]; then
  ok "a second install replaces the extensions"
else
  not_ok "a second install replaces the extensions"
fi

# Machines the release doesn't build for fail with a reason, and install nothing.
for case in "Darwin x86_64 Intel" "FreeBSD amd64 FreeBSD" "Linux riscv64 riscv64"; do
  set -- $case
  prefix="$work/prefix-unsupported"
  if install_as "$1" "$2" "$prefix" "$work/release"; then
    not_ok "$1 $2 is refused"
  elif grep -q "$3" "$work/out" && [ ! -e "$prefix" ]; then
    ok "$1 $2 is refused: $(cat "$work/out")"
  else
    not_ok "$1 $2 is refused with a reason"
    cat "$work/out" >&2
  fi
done

# A tarball that doesn't match SHA256SUMS installs nothing.
cp -R "$work/release" "$work/tampered"
printf 'x' >>"$work/tampered/latest/download/muon-runner-x86_64-unknown-linux-gnu.tar.gz"
prefix="$work/prefix-tampered"
if install_as Linux x86_64 "$prefix" "$work/tampered"; then
  not_ok "a tampered tarball is refused"
elif grep -q "doesn't match SHA256SUMS" "$work/out" && [ ! -e "$prefix" ]; then
  ok "a tampered tarball is refused and nothing is installed"
else
  not_ok "a tampered tarball is refused and nothing is installed"
  cat "$work/out" >&2
fi

# So does a tarball SHA256SUMS doesn't list.
cp -R "$work/release" "$work/unlisted"
grep -v aarch64-unknown-linux-gnu "$work/release/latest/download/SHA256SUMS" >"$work/unlisted/latest/download/SHA256SUMS"
prefix="$work/prefix-unlisted"
if install_as Linux aarch64 "$prefix" "$work/unlisted"; then
  not_ok "a tarball missing from SHA256SUMS is refused"
elif grep -q "no entry" "$work/out" && [ ! -e "$prefix" ]; then
  ok "a tarball missing from SHA256SUMS is refused and nothing is installed"
else
  not_ok "a tarball missing from SHA256SUMS is refused and nothing is installed"
  cat "$work/out" >&2
fi

# --version downloads from that release's folder instead of latest.
mkdir -p "$work/release/download"
cp -R "$work/release/latest/download" "$work/release/download/v9.9.9"
rm -rf "$work/release/latest"
prefix="$work/prefix-version"
if FAKE_OS=Linux FAKE_ARCH=x86_64 PATH="$work/fakebin:$PATH" MUON_RUNNER_RELEASES="file://$work/release" \
  sh "$script" --prefix "$prefix" --version v9.9.9 >"$work/out" 2>&1 && [ -x "$prefix/bin/muon-runner" ]; then
  ok "--version downloads that release"
else
  not_ok "--version downloads that release"
  cat "$work/out" >&2
fi

if [ "$failures" -gt 0 ]; then
  echo "$failures failed" >&2
  exit 1
fi
echo "all passed"

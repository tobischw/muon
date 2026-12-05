// The `contributes` search filter (docs/marketplace-protocol.md §6.2): the
// version an entry is judged by, and whether that version adds one of the
// asked-for kinds. Kinds are the manifest's `contributes` keys, which each
// version's `contributes` counts (§3.4), so indexes need no other field.

import { satisfies } from "./semver.mjs";

/** The kinds in a `contributes` parameter: comma-separated, blanks dropped. */
export function parseKinds(text) {
  return (text ?? "")
    .split(",")
    .map((kind) => kind.trim())
    .filter(Boolean);
}

/** The version a client offers: the newest that isn't yanked and, given `muon`, runs on it. */
export function offeredVersion(entry, muon = null) {
  return entry.versions.find((version) => !version.yanked && (!muon || runsOn(muon, version.engines.muon))) ?? null;
}

/** Whether the offered version contributes at least one of `kinds`; no kinds matches every entry. */
export function contributesAny(entry, kinds, muon = null) {
  if (kinds.length === 0) return true;
  const counts = offeredVersion(entry, muon)?.contributes ?? {};
  return kinds.some((kind) => (counts[kind] ?? 0) > 0);
}

/** A range that can't be read matches no version (§3.3). */
export function runsOn(muon, range) {
  try {
    return satisfies(muon, range);
  } catch {
    return false;
  }
}

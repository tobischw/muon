// What someone pasted or typed into the join sheet (docs/multiplayer/ux.md §4): an invite link,
// possibly inside a sentence, or a code, possibly with the host's address after it. Pure; the
// engine checks the invite itself.

export type JoinInput =
  | { kind: "empty" }
  | { kind: "link"; link: string }
  | { kind: "code"; code: string; address: string | null }
  | { kind: "unknown" };

const LINK = /muon:\/\/join#\S+/;
// 16 Crockford base32 characters, in groups of four or not (protocol §12.2).
const CODE = /^([0-9a-z]{4})[- ]?([0-9a-z]{4})[- ]?([0-9a-z]{4})[- ]?([0-9a-z]{4})$/i;
const ADDRESS = /^wss?:\/\/\S+$/i;

export function readJoinInput(text: string): JoinInput {
  const trimmed = text.trim();
  if (!trimmed) return { kind: "empty" };
  const link = trimmed.match(LINK);
  if (link) return { kind: "link", link: link[0] };
  // "7KQ4-XM2P-9DRT-Q3VB" alone, or with "wss://…" after it, as the share dialog shows them.
  const [first, ...rest] = trimmed.split(/\s+/);
  const code = codeOf(first) ?? codeOf(trimmed.replace(/\s+wss?:\/\/\S+$/i, ""));
  if (!code) return { kind: "unknown" };
  const address = rest.find((part) => ADDRESS.test(part)) ?? null;
  return { kind: "code", code, address };
}

function codeOf(text: string): string | null {
  const groups = text.match(CODE);
  return groups ? groups.slice(1).join("-").toUpperCase() : null;
}

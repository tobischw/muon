/**
 * A short token count: 950 → "950", 4321 → "4.3k", 200000 → "200k", 1048576 → "1M". One decimal
 * below 10k and for millions, trailing ".0" dropped.
 */
export function formatTokens(n: number): string {
  if (n < 1000) return String(n);
  const k = Number((n / 1000).toFixed(n < 10_000 ? 1 : 0));
  if (k < 1000) return `${k}k`;
  return `${Number((n / 1_000_000).toFixed(1))}M`;
}

/** A coarse "how long ago" for a millisecond timestamp. */
export function formatRelative(at: number, now: number): string {
  const s = Math.max(0, Math.floor((now - at) / 1000));
  if (s < 45) return "just now";
  const m = Math.round(s / 60);
  if (m < 60) return `${m}m ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h}h ago`;
  return `${Math.round(h / 24)}d ago`;
}

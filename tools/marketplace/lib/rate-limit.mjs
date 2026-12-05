// Per-client token buckets for the API (docs/marketplace-protocol.md §6.6).
// Each client may burst up to `perMinute` requests, and the bucket refills at
// `perMinute` per minute.

/** Buckets idle this long are full again, so they can be forgotten. */
const FORGET_AFTER_MS = 60_000;

/**
 * @param {{perMinute: number, now?: () => number}} options `perMinute` 0 disables limiting.
 * @returns {(client: string) => {allowed: true} | {allowed: false, retryAfterSeconds: number}}
 */
export function createRateLimiter({ perMinute, now = Date.now }) {
  if (perMinute <= 0) return () => ({ allowed: true });
  const perMs = perMinute / 60_000;
  const buckets = new Map();
  return (client) => {
    const time = now();
    if (buckets.size > 10_000) forgetIdle(buckets, time);
    const bucket = buckets.get(client) ?? { tokens: perMinute, at: time };
    bucket.tokens = Math.min(perMinute, bucket.tokens + (time - bucket.at) * perMs);
    bucket.at = time;
    buckets.set(client, bucket);
    if (bucket.tokens >= 1) {
      bucket.tokens -= 1;
      return { allowed: true };
    }
    return { allowed: false, retryAfterSeconds: Math.max(1, Math.ceil((1 - bucket.tokens) / perMs / 1000)) };
  };
}

function forgetIdle(buckets, time) {
  for (const [client, bucket] of buckets) if (time - bucket.at > FORGET_AFTER_MS) buckets.delete(client);
}

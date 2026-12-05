import { useRef } from "react";

/**
 * Keys present on first render; anything added later can animate in. A new `scope`
 * (e.g. another agent in the same view) starts over from its keys at that render.
 */
export function useSeenKeys(keys: readonly string[], scope?: string): ReadonlySet<string> {
  const seen = useRef<{ scope: string | undefined; keys: Set<string> } | null>(null);
  if (seen.current === null || seen.current.scope !== scope) seen.current = { scope, keys: new Set(keys) };
  return seen.current.keys;
}

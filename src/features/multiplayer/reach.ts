// The share dialog's "Reachable through" line (docs/multiplayer/ux.md §3): how people on other
// networks reach this Mac, from the addresses its invites carry. Pure.

/** "Tailscale (100.101.1.2), Relay (relay.example.org)", or null when only this Mac can reach it. */
export function reachableThrough(addresses: readonly string[]): string | null {
  const ways: string[] = [];
  for (const address of addresses) {
    const url = parse(address);
    if (!url) continue;
    const host = url.hostname.replace(/^\[|\]$/g, "");
    // A relay's address is `wss://relay/c/<host id>` (protocol §3.7).
    const way = url.pathname.startsWith("/c/") ? `Relay (${host})` : isTailscale(host) ? `Tailscale (${host})` : null;
    if (way && !ways.includes(way)) ways.push(way);
  }
  return ways.length > 0 ? ways.join(", ") : null;
}

function parse(address: string): URL | null {
  try {
    return new URL(address);
  } catch {
    return null;
  }
}

/** A tailnet name, or an address in Tailscale's ranges (100.64.0.0/10, fd7a:115c:a1e0::/48). */
function isTailscale(host: string): boolean {
  if (host.endsWith(".ts.net")) return true;
  if (host.toLowerCase().startsWith("fd7a:115c:a1e0:")) return true;
  const octets = host.split(".").map(Number);
  return octets.length === 4 && octets[0] === 100 && (octets[1] & 0xc0) === 64;
}

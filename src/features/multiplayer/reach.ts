// The share dialog's "Reachable through" line (docs/multiplayer/ux.md §3): how people on other
// computers reach this Mac, from the addresses its invites carry; and before the first share, what
// the setup check found, in a line or two with one way to fix it. Pure.
import type { Reachability } from "@/lib/protocol";

export const TAILSCALE_DOWNLOAD = "https://tailscale.com/download";

/** What the first-share check says, and the one thing that would fix it, if anything needs fixing. */
export interface ReachVerdict {
  line: string;
  fix: "relay" | "tailscale" | null;
}

export const FIX_LABEL: Record<"relay" | "tailscale", string> = {
  relay: "Set up a relay",
  tailscale: "Install Tailscale",
};

export function reachVerdict(check: Reachability): ReachVerdict {
  const working = check.relays.filter((r) => r.reachable).map((r) => hostOf(r.url));
  const broken = check.relays.filter((r) => !r.reachable).map((r) => hostOf(r.url));
  if (working.length > 0) {
    const through = `through ${working.join(" and ")}`;
    const tailnet = check.tailscale ? ", and on your tailnet through Tailscale" : "";
    return {
      line: `People on other networks can reach this Mac ${through}${tailnet}.`,
      fix: null,
    };
  }
  const nearby = nearbyPeople(check);
  if (broken.length > 0) {
    const still = nearby ? ` People on ${nearby} can still reach this Mac.` : "";
    return {
      line: `${broken.join(" and ")} didn't answer.${still}`,
      fix: "relay",
    };
  }
  if (check.tailscale && check.localNetwork)
    return {
      line: `Only people on ${nearby} can reach this Mac.`,
      fix: "relay",
    };
  if (check.tailscale)
    return {
      line: "Only people on your tailnet can reach this Mac, through Tailscale.",
      fix: "relay",
    };
  if (check.localNetwork)
    return {
      line: "Only people on the same network can reach this Mac.",
      fix: "tailscale",
    };
  return {
    line: "Nobody on another computer can reach this Mac yet.",
    fix: "tailscale",
  };
}

/** Who can reach this Mac without a relay: "your tailnet", "the same network", or both. */
function nearbyPeople(check: Reachability): string | null {
  const nearby = [check.tailscale && "your tailnet", check.localNetwork && "the same network"].filter(Boolean);
  return nearby.length > 0 ? nearby.join(" or ") : null;
}

function hostOf(url: string): string {
  return parse(url)?.host || url;
}

/**
 * "Tailscale (100.101.1.2), Relay (relay.example.org), Same network (192.168.1.20)", in the order invites
 * carry them, or null when only this Mac can reach it.
 */
export function reachableThrough(addresses: readonly string[]): string | null {
  const ways: string[] = [];
  for (const address of addresses) {
    const url = parse(address);
    if (!url) continue;
    const host = url.hostname.replace(/^\[|\]$/g, "");
    const way = wayIn(url, host);
    if (way && !ways.includes(way)) ways.push(way);
  }
  return ways.length > 0 ? ways.join(", ") : null;
}

function wayIn(url: URL, host: string): string | null {
  // A relay's address is `wss://relay/c/<host id>` (protocol §3.7).
  if (url.pathname.startsWith("/c/")) return `Relay (${host})`;
  if (isTailscale(host)) return `Tailscale (${host})`;
  if (isLocalNetwork(host)) return `Same network (${host})`;
  return null;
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

/**
 * A name or address only the local network reaches: RFC 1918, link-local, IPv6 unique local (fc00::/7,
 * after Tailscale's part of it), or an mDNS `.local` name.
 */
function isLocalNetwork(host: string): boolean {
  const lower = host.toLowerCase();
  if (lower.endsWith(".local")) return true;
  if (/^f[cd][0-9a-f]{2}:/.test(lower) || /^fe[89ab][0-9a-f]:/.test(lower)) return true;
  const octets = host.split(".").map(Number);
  if (octets.length !== 4 || octets.some((o) => !Number.isInteger(o))) return false;
  const [a, b] = octets;
  return a === 10 || (a === 172 && (b & 0xf0) === 16) || (a === 192 && b === 168) || (a === 169 && b === 254);
}

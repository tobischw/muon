import { describe, expect, it } from "vitest";
import { reachableThrough } from "./reach";

describe("reachableThrough", () => {
  it("names Tailscale and relays, in the order invites carry them", () => {
    const addresses = [
      "ws://100.101.1.2:7391/chamber",
      "wss://relay.example.org/c/h_7q2mx4kdhw3ra5ntj6bzyfe2lu",
      "ws://127.0.0.1:7391/chamber",
    ];
    expect(reachableThrough(addresses)).toBe("Tailscale (100.101.1.2), Relay (relay.example.org)");
  });

  it("knows tailnet names and Tailscale's IPv6 range", () => {
    expect(reachableThrough(["wss://tobis-mac.tail4a2b.ts.net:7391/chamber"])).toBe("Tailscale (tobis-mac.tail4a2b.ts.net)");
    expect(reachableThrough(["ws://[fd7a:115c:a1e0::1]:7391/chamber"])).toBe("Tailscale (fd7a:115c:a1e0::1)");
  });

  it("is null when only this Mac can reach it", () => {
    expect(reachableThrough(["ws://127.0.0.1:7391/chamber"])).toBeNull();
    expect(reachableThrough(["ws://100.128.0.1:7391/chamber", "not a url"])).toBeNull();
    expect(reachableThrough([])).toBeNull();
  });
});

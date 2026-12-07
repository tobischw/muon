import { describe, expect, it } from "vitest";
import { reachableThrough, reachVerdict } from "./reach";

describe("reachableThrough", () => {
  it("names Tailscale, relays and the same network, in the order invites carry them", () => {
    const addresses = [
      "ws://100.101.1.2:7391/chamber",
      "wss://relay.example.org/c/h_7q2mx4kdhw3ra5ntj6bzyfe2lu",
      "ws://192.168.1.20:7391/chamber",
      "ws://127.0.0.1:7391/chamber",
    ];
    expect(reachableThrough(addresses)).toBe(
      "Tailscale (100.101.1.2), Relay (relay.example.org), Same network (192.168.1.20)",
    );
  });

  it("knows the local network's ranges and .local names", () => {
    const hosts = ["10.0.0.2", "172.16.5.4", "172.31.0.1", "169.254.10.20", "fd12::1", "fe80::1", "tobis-mac.local"];
    for (const host of hosts) {
      const address = host.includes(":") ? `ws://[${host}]:7391/chamber` : `ws://${host}:7391/chamber`;
      expect(reachableThrough([address])).toBe(`Same network (${host})`);
    }
    expect(reachableThrough(["ws://172.32.0.1:7391/chamber", "ws://8.8.8.8:7391/chamber"])).toBeNull();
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

describe("reachVerdict", () => {
  const relay = (url: string, reachable: boolean) => ({ url, reachable });

  it("is happy with a relay that answered, and mentions the tailnet too", () => {
    expect(
      reachVerdict({
        relays: [relay("wss://relay.acme.dev", true)],
        localNetwork: false,
      }),
    ).toEqual({
      line: "People on other networks can reach this Mac through relay.acme.dev.",
      fix: null,
    });
    const both = reachVerdict({
      tailscale: "100.101.1.2",
      relays: [relay("wss://relay.acme.dev", true), relay("wss://old.acme.dev", false)],
      localNetwork: false,
    });
    expect(both).toEqual({
      line: "People on other networks can reach this Mac through relay.acme.dev, and on your tailnet through Tailscale.",
      fix: null,
    });
  });

  it("names a relay that didn't answer and offers relay setup", () => {
    expect(
      reachVerdict({
        relays: [relay("wss://relay.acme.dev", false)],
        localNetwork: false,
      }),
    ).toEqual({ line: "relay.acme.dev didn't answer.", fix: "relay" });
    expect(
      reachVerdict({
        tailscale: "100.101.1.2",
        relays: [relay("ws://127.0.0.1:7392", false)],
        localNetwork: false,
      }),
    ).toEqual({
      line: "127.0.0.1:7392 didn't answer. People on your tailnet can still reach this Mac.",
      fix: "relay",
    });
    expect(
      reachVerdict({
        tailscale: "100.101.1.2",
        relays: [relay("wss://relay.acme.dev", false)],
        localNetwork: true,
      }),
    ).toEqual({
      line: "relay.acme.dev didn't answer. People on your tailnet or the same network can still reach this Mac.",
      fix: "relay",
    });
  });

  it("says who's left out without a relay", () => {
    expect(
      reachVerdict({
        tailscale: "100.101.1.2",
        relays: [],
        localNetwork: false,
      }),
    ).toEqual({
      line: "Only people on your tailnet can reach this Mac, through Tailscale.",
      fix: "relay",
    });
    expect(reachVerdict({ tailscale: "100.101.1.2", relays: [], localNetwork: true })).toEqual({
      line: "Only people on your tailnet or the same network can reach this Mac.",
      fix: "relay",
    });
    expect(reachVerdict({ relays: [], localNetwork: true })).toEqual({
      line: "Only people on the same network can reach this Mac.",
      fix: "tailscale",
    });
    expect(reachVerdict({ relays: [], localNetwork: false })).toEqual({
      line: "Nobody on another computer can reach this Mac yet.",
      fix: "tailscale",
    });
  });
});

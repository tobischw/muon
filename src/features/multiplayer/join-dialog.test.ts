import { describe, expect, it } from "vitest";
import type { InvitePreview, TeamInfo } from "@/lib/protocol";
import { canJoin, checkedInAdvance, codeAddress, directoryLine, errorLine, readCodeTo, serverAt, teamServers } from "./join-dialog";

const BUILD = { name: "Acme build server", url: "wss://muon.acme.dev/chamber", hostKey: "a2V5" };
const STAGING = { name: "Staging", url: "wss://staging.acme.dev/chamber", hostKey: "b2V5" };

function team(id: string, servers: (typeof BUILD)[]): TeamInfo {
  return { id, extensionId: "acme.team", name: id, relays: [], servers, presets: [], policy: {} };
}

const LINK = { kind: "link", link: "muon://join#c1.a.b.c" } as const;
const CODE = { kind: "code", code: "7KQ4-XM2P-9DRT-Q3VB", address: null } as const;
const PREVIEW: InvitePreview = { byCode: false, inviter: "Tobi", hostName: "Tobi's Mac" };

describe("teamServers", () => {
  it("lists each server once across teams", () => {
    const servers = teamServers([team("a", [BUILD]), team("b", [{ ...BUILD, url: `${BUILD.url}/` }, STAGING])]);
    expect(servers.map((s) => s.name)).toEqual(["Acme build server", "Staging"]);
  });

  it("finds a server by its address", () => {
    expect(serverAt("WSS://muon.acme.dev/chamber/", [BUILD, STAGING])).toBe(BUILD);
    expect(serverAt("wss://other.example.org/chamber", [BUILD])).toBeNull();
    expect(serverAt("  ", [BUILD])).toBeNull();
  });
});

describe("checkedInAdvance", () => {
  it("is true for links, and for codes to a team's server", () => {
    expect(checkedInAdvance(LINK, "", [])).toBe(true);
    expect(checkedInAdvance(CODE, BUILD.url, [BUILD])).toBe(true);
    expect(checkedInAdvance({ ...CODE, address: BUILD.url }, "", [BUILD])).toBe(true);
  });

  it("is false for a code to an address no team names", () => {
    expect(checkedInAdvance(CODE, "wss://tobis-mac.ts.net:7391/chamber", [BUILD])).toBe(false);
    expect(checkedInAdvance(CODE, "", [])).toBe(false);
  });
});

describe("canJoin", () => {
  it("needs a valid invite and a name", () => {
    expect(canJoin(LINK, PREVIEW, "Gisela", "", false)).toBe(true);
    expect(canJoin(LINK, PREVIEW, "  ", "", false)).toBe(false);
    expect(canJoin(LINK, { ...PREVIEW, problem: "expired" }, "Gisela", "", false)).toBe(false);
    expect(canJoin(LINK, null, "Gisela", "", false)).toBe(false);
    expect(canJoin(LINK, PREVIEW, "Gisela", "", true)).toBe(false);
  });

  it("needs an address for a code, pasted with it or typed", () => {
    const byCode: InvitePreview = { byCode: true };
    expect(canJoin(CODE, byCode, "Gisela", "", false)).toBe(false);
    expect(canJoin(CODE, byCode, "Gisela", "wss://x/chamber", false)).toBe(true);
    expect(canJoin({ ...CODE, address: "wss://x/chamber" }, byCode, "Gisela", "", false)).toBe(true);
    expect(codeAddress({ ...CODE, address: "wss://pasted" }, "wss://typed")).toBe("wss://pasted");
    expect(codeAddress(LINK, "wss://typed")).toBeNull();
  });
});

describe("directoryLine", () => {
  it("says why nothing is listed", () => {
    expect(directoryLine({ member: false, waiting: false, projects: [] })).toBe("Ask to join to see its projects.");
    expect(directoryLine({ member: false, waiting: true, projects: [] })).toBe("Waiting to be let in.");
    expect(directoryLine({ member: true, waiting: false, projects: [] })).toBe("Nothing else is listed for you.");
    expect(directoryLine({ member: true, waiting: false, projects: [{ id: "p_shop", name: "shop" }] })).toBeNull();
  });
});

describe("readCodeTo", () => {
  it("names the inviter, or whoever runs the server", () => {
    expect(readCodeTo(PREVIEW, null)).toBe("Tobi");
    expect(readCodeTo(null, BUILD)).toBe("whoever runs Acme build server");
    expect(readCodeTo(null, null)).toBe("the person who invited you");
  });
});

describe("errorLine", () => {
  it("keeps the first line, without prefixes", () => {
    expect(errorLine("Error: This invite has expired.")).toBe("This invite has expired.");
    expect(errorLine(new Error("The host didn't answer in time\nat connect"))).toBe("The host didn't answer in time.");
    expect(errorLine("Couldn't reach the host: Connection refused (os error 61)")).toBe("Couldn't reach the host.");
    expect(errorLine("")).toBe("Something went wrong.");
  });
});

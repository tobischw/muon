import { describe, expect, it } from "vitest";
import type { RunnerSummary, TeamDirectory, TeamInfo } from "@/lib/protocol";
import { needingSignIn, signedInAs, signInAction, signInServers, standingLine, teamProjects } from "./team-sign-in";

const server = { name: "Acme build server", url: "wss://muon.acme.dev/chamber", hostKey: "k" };
const acme: TeamInfo = {
  id: "acme.team/acme",
  extensionId: "acme.team",
  name: "Acme",
  relays: [],
  servers: [server],
  presets: [],
  policy: {},
  sso: { issuer: "https://acme.okta.com", clientId: "0oa8", scopes: [], params: {} },
};
const runner = (state: RunnerSummary["state"], projects: RunnerSummary["projects"] = []): RunnerSummary => ({
  id: "r_1",
  name: "Acme build server",
  url: "wss://muon.acme.dev/chamber/",
  local: false,
  isDefault: false,
  state,
  kind: "shared",
  you: { id: "m_1", label: "Ana Lopes", name: "Ana Lopes", color: 3, role: "viewer" },
  projects,
});

describe("signInServers", () => {
  it("lists the servers of teams with sign-in, matched to this Mac's links by address", () => {
    const noSso: TeamInfo = { ...acme, id: "b/b", sso: undefined, servers: [{ ...server, url: "wss://other" }] };
    const [only, ...rest] = signInServers([acme, noSso, acme], [runner("connected")]);
    expect(rest).toEqual([]);
    expect(only.standing).toBe("signedIn");
    expect(signedInAs(only)).toBe("Ana Lopes");
    expect(signInAction(only)).toBeNull();
  });

  it("says what each standing needs", () => {
    const [out] = signInServers([acme], []);
    expect([out.standing, signInAction(out), standingLine(out)]).toEqual(["signedOut", "Sign in with Acme", null]);
    const [lapsed] = signInServers([acme], [runner("signInAgain")]);
    expect([lapsed.standing, signInAction(lapsed), signedInAs(lapsed)]).toEqual(["signInAgain", "Sign in again", null]);
    const [removed] = signInServers([acme], [runner("authFailed")]);
    expect(standingLine(removed)).toBe("Your Acme account no longer has access to Acme build server.");
    expect(needingSignIn([out, lapsed, removed, ...signInServers([acme], [runner("connecting")])])).toHaveLength(3);
  });
});

describe("teamProjects", () => {
  it("lists yours, then those a rule opens, then those to ask for, each by name", () => {
    const directory: TeamDirectory = {
      member: true,
      waiting: false,
      projects: [
        { id: "p_infra", name: "infra" },
        { id: "p_docs", name: "docs-site", description: "The public docs", role: "collaborator" },
        { id: "p_api", name: "api", role: "viewer" },
        { id: "p_shop", name: "shop-app", role: "collaborator" },
      ],
    };
    const rows = teamProjects(runner("connected", [{ id: "p_shop", name: "shop-app" }]), directory);
    expect(rows.map((r) => [r.name, r.kind])).toEqual([
      ["shop-app", "in"],
      ["api", "open"],
      ["docs-site", "open"],
      ["infra", "ask"],
    ]);
    expect(rows[2].description).toBe("The public docs");
    expect(teamProjects(null, null)).toEqual([]);
  });
});

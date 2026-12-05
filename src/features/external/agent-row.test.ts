import { describe, expect, it } from "vitest";
import type { ExternalAgentSummary } from "@/lib/protocol";
import { agentOrigin, contributedAgentId, mentionable, withAgentEnabled, withEnabled } from "./agent-row";
import { mentionOptions } from "./composer-mentions";
import { needingConsent } from "./mentions";

function agent(id: string, name: string, more: Partial<ExternalAgentSummary> = {}): ExternalAgentSummary {
  return {
    id,
    name,
    icon: null,
    color: null,
    description: "",
    source: "example.com",
    url: "https://example.com/a2a",
    share: "full",
    extensionId: null,
    auth: "none",
    takesToken: false,
    files: { access: "ask", globs: [], declaredAccess: "ask", declaredGlobs: [], userAccess: null, userGlobs: [] },
    agentInitiated: { contact: "ask", declared: "ask", user: null },
    enabled: true,
    file: null,
    credential: null,
    card: null,
    ...more,
  };
}

const river = agent("acme.river/river", "River", { extensionId: "acme.river" });
const mika = agent("mika", "Mika", { file: "/home/me/.muon/agents/mika.json" });

describe("withAgentEnabled", () => {
  it("adds and removes the id, once", () => {
    expect(withAgentEnabled([], river.id, false)).toEqual([river.id]);
    expect(withAgentEnabled([river.id], river.id, false)).toEqual([river.id]);
    expect(withAgentEnabled(["mika", river.id], river.id, true)).toEqual(["mika"]);
  });
});

describe("withEnabled", () => {
  it("follows the setting, keeping the engine's view until it loads", () => {
    const agents = [river, mika];
    expect(withEnabled(agents, undefined)).toBe(agents);
    expect(withEnabled(agents, [])).toBe(agents);
    expect(withEnabled(agents, ["mika"]).map((a) => a.enabled)).toEqual([true, false]);
    expect(withEnabled([{ ...river, enabled: false }], []).map((a) => a.enabled)).toEqual([true]);
  });
});

describe("autocomplete", () => {
  it("leaves turned-off agents out, so a typed @Mika stays plain text", () => {
    const agents = mentionable(withEnabled([river, mika], ["mika"]));
    expect(mentionOptions(agents, "").map((o) => o.id)).toEqual([river.id, "agent"]);
    expect(mentionOptions(agents, "mi")).toEqual([]);
    expect(needingConsent("@Mika hi", agents, [])).toEqual([]);
  });
});

describe("agentOrigin", () => {
  it("names the extension, or points at the file", () => {
    expect(agentOrigin(river, [{ id: "acme.river", displayName: "River for Muon" }])).toEqual({
      kind: "extension",
      extensionId: "acme.river",
      name: "River for Muon",
    });
    expect(agentOrigin(river, [])).toMatchObject({ name: "acme.river" });
    expect(agentOrigin(mika, [])).toEqual({ kind: "file", path: "/home/me/.muon/agents/mika.json" });
  });

  it("builds an extension agent's participant id", () => {
    expect(contributedAgentId("acme.river", "river")).toBe(river.id);
  });
});

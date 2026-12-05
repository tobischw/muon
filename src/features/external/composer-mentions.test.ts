import { describe, expect, it } from "vitest";
import type { ExternalAgentSummary } from "@/lib/protocol";
import { mentionOptions, newThreadMentions } from "./composer-mentions";
import { needingConsent } from "./mentions";

function agent(id: string, name: string): ExternalAgentSummary {
  return {
    id,
    name,
    icon: null,
    color: null,
    description: "",
    source: "localhost:4747",
    url: "http://localhost:4747/a2a",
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
  };
}

const mika = agent("muon-samples.mika/mika", "Mika");

describe("newThreadMentions", () => {
  it("offers the agents after @, with the thread's own agent", () => {
    const { agents } = newThreadMentions([mika]);
    expect(mentionOptions(agents, "").map((o) => o.name)).toEqual(["Mika", "Agent"]);
  });

  it("asks before the first mention, since the thread is shared with no one", () => {
    const { agents, joined } = newThreadMentions([mika]);
    expect(needingConsent("@Mika what should we call this?", agents, joined)).toEqual([mika]);
    expect(needingConsent("@Mika again", agents, [...joined, mika.id])).toEqual([]);
  });

  it("offers nothing without agents", () => {
    expect(mentionOptions(newThreadMentions([]).agents, "")).toEqual([]);
  });
});

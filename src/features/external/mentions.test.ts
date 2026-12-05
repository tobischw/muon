import { describe, expect, it } from "vitest";
import type { ExternalAgentSummary } from "@/lib/protocol";
import { insertMention, listNames, matchAgents, mentionedAgents, mentionQuery, mentionRanges, needingConsent, splitMentions } from "./mentions";

function agent(id: string, name: string): ExternalAgentSummary {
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
  };
}

const river = agent("acme.river/river", "River");
const mika = agent("muon-samples.mika/mika", "Mika");
const agents = [river, mika];

describe("mentionedAgents", () => {
  it("finds names and ids in order, once each", () => {
    expect(mentionedAgents("@mika and @River, thoughts? @river", agents)).toEqual([mika, river]);
  });

  it("ignores emails, longer words and @agent", () => {
    expect(mentionedAgents("mail mika@river.com, ask @Rivers or @agent", agents)).toEqual([]);
  });
});

describe("mentionRanges", () => {
  it("marks each mention, @ included, by name or id", () => {
    expect(mentionRanges("@river, ask @Mika.", agents)).toEqual([
      { start: 0, end: 6, agent: river },
      { start: 12, end: 17, agent: mika },
    ]);
  });

  it("skips @agent and partial names", () => {
    expect(mentionRanges("@agent @Riv @Rivers", agents)).toEqual([]);
  });
});

describe("splitMentions", () => {
  it("cuts text into plain runs and mentions", () => {
    expect(splitMentions("hi @River!", agents)).toEqual([
      { text: "hi ", agent: null },
      { text: "@River", agent: river },
      { text: "!", agent: null },
    ]);
    expect(splitMentions("", agents)).toEqual([]);
  });
});

describe("mentionQuery", () => {
  it("sees an @ being typed at the caret", () => {
    expect(mentionQuery("hey @Ri", 7)).toEqual({ start: 4, query: "Ri" });
    expect(mentionQuery("@", 1)).toEqual({ start: 0, query: "" });
  });

  it("ignores emails and finished words", () => {
    expect(mentionQuery("a@b", 3)).toBeNull();
    expect(mentionQuery("@River ", 7)).toBeNull();
  });
});

describe("matchAgents", () => {
  it("puts prefix matches first", () => {
    expect(matchAgents([agent("x/vermi", "Vermi"), river], "r")).toEqual([river, agent("x/vermi", "Vermi")]);
    expect(matchAgents(agents, "")).toEqual(agents);
  });
});

describe("insertMention", () => {
  it("replaces the query with the name and a space", () => {
    expect(insertMention("hi @ri there", 3, 6, "River")).toEqual({ text: "hi @River there", caret: 10 });
  });
});

describe("needingConsent", () => {
  it("lists mentioned agents not yet in the thread", () => {
    expect(needingConsent("@River @Mika", agents, [river.id])).toEqual([mika]);
  });
});

describe("listNames", () => {
  it("joins names in plain English", () => {
    expect(listNames(["River"])).toBe("River");
    expect(listNames(["River", "Mika", "Ada"])).toBe("River, Mika and Ada");
  });
});

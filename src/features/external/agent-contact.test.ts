import { describe, expect, it } from "vitest";
import type { AgentContactPolicy, ExternalAskRequest } from "@/lib/protocol";
import { askCardLines, askDecisionLine, contactChoice, contactSummary } from "./agent-contact";

const ask: ExternalAskRequest = {
  participantId: "acme.river/river",
  name: "River",
  icon: null,
  source: "river.example.com",
  askedBy: "t1",
  askedByName: null,
  message: "Is the retry idempotent?",
  sharesThread: true,
  files: [],
  joins: false,
};

const policy = (contact: AgentContactPolicy["contact"], declared = contact, user: AgentContactPolicy["user"] = null) => ({
  contact,
  declared,
  user,
});

describe("agent contact", () => {
  it("summarizes the policy, noting a declared default", () => {
    expect(contactSummary(policy("ask"))).toBe("The agent asks you before contacting it");
    expect(contactSummary(policy("allow"))).toBe("The agent may contact it without asking (as it declares)");
    expect(contactSummary(policy("never", "ask", "never"))).toBe("The agent can't contact it");
  });

  it("goes back to the declaration when it's picked", () => {
    expect(contactChoice(policy("allow", "ask", "allow"), "ask")).toBeNull();
    expect(contactChoice(policy("ask"), "never")).toBe("never");
  });

  it("says what the card shares and that allowing joins the thread", () => {
    expect(askCardLines(ask)).toEqual(["Shares the thread and this message"]);
    expect(askCardLines({ ...ask, sharesThread: false, files: ["src/a.ts"], joins: true })).toEqual([
      "Shares just this message",
      "Files, per your file rules: src/a.ts",
      "Allowing also shares this thread with River (river.example.com), as mentioning it would.",
    ]);
  });

  it("sums up an answered card", () => {
    expect(askDecisionLine(ask, "allowAlways")).toBe("Always allowed · River in this project");
    expect(askDecisionLine(ask, "deny")).toBe("Declined · ask River");
  });
});

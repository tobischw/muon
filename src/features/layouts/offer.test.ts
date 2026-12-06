import { describe, expect, it } from "vitest";
import type { LayoutProfileContribution, LayoutSuggestion } from "@/lib/protocol";
import type { LayoutItem } from "@/store/agents";
import { offerOf, pickOffer, profileKey, suggestionsFor, type OfferInputs } from "./offer";

const profile = (id: string, title: string): LayoutProfileContribution => ({
  id: `muon.layouts/${id}`,
  extensionId: "muon.layouts",
  title,
  description: `${title} things`,
  spec: { sidebar: [], main: { panels: ["thread"] } },
  detectFiles: [],
});
const PROFILES = [profile("website", "Website"), profile("backend", "Backend / API")];

const suggestion = (over: Partial<LayoutSuggestion>): LayoutSuggestion => ({ id: "s1", profile: null, spec: null, title: "Suggested layout", reason: "Because", ...over });
const byAgent = (over: Partial<LayoutSuggestion>): LayoutItem => ({ kind: "layout", suggestion: suggestion(over), person: false, key: "1", at: 1 });
const byPerson = (over: Partial<LayoutSuggestion>, by = "m_ana"): LayoutItem => ({ ...byAgent({ reason: "", ...over }), person: true, by });

const inputs = (over: Partial<OfferInputs> = {}): OfferInputs => ({ suggestions: [], detected: [], profiles: PROFILES, handled: new Set(), untouched: true, ...over });

const logs = { sidebar: [], main: { split: "row" as const, children: [{ panels: ["thread" as const] }, { panels: ["terminal"] }] } };

describe("pickOffer", () => {
  it("offers an agent's profile with its reason", () => {
    const offer = pickOffer(inputs({ suggestions: [byAgent({ profile: "muon.layouts/website", reason: "The dev server is up" })] }));
    expect(offer).toMatchObject({ key: "profile:muon.layouts/website", title: "Website", description: "Website things", reason: "The dev server is up", source: "agent" });
  });

  it("describes an agent's own spec", () => {
    const offer = pickOffer(inputs({ suggestions: [byAgent({ id: "call_9", spec: logs, title: "Logs" })] }));
    expect(offer).toMatchObject({ key: "spec:call_9", title: "Logs", description: "Terminal beside the thread" });
  });

  it("never offers what was applied or passed on, nor a profile that's gone", () => {
    const handled = new Set([profileKey("muon.layouts/website")]);
    const suggestions = [byAgent({ profile: "muon.layouts/website" }), byAgent({ profile: "acme.kit/gone" }), byAgent({ profile: "muon.layouts/backend" })];
    expect(pickOffer(inputs({ suggestions, handled }))?.title).toBe("Backend / API");
    expect(pickOffer(inputs({ suggestions: suggestions.slice(0, 2), handled }))).toBeNull();
  });

  it("lets the project's files offer their first profile, only on an untouched tab and only once", () => {
    const detected = ["muon.layouts/website", "muon.layouts/backend"];
    expect(pickOffer(inputs({ detected }))).toMatchObject({ title: "Website", reason: null, source: "files" });
    expect(pickOffer(inputs({ detected, untouched: false }))).toBeNull();
    // Passing on Website doesn't bring up Backend next.
    expect(pickOffer(inputs({ detected, handled: new Set([profileKey("muon.layouts/website")]) }))).toBeNull();
  });
});

describe("offerOf", () => {
  it("keeps a person's suggestion apart from the same profile an agent suggested", () => {
    const shared = byPerson({ id: "ls_1", spec: logs, title: "Logs" });
    expect(offerOf(shared, PROFILES)).toMatchObject({ key: "shared:ls_1", title: "Logs", reason: null, source: "person" });
    // Passing on the agent's Website doesn't pass on Ana's.
    const handled = new Set([profileKey("muon.layouts/website")]);
    expect(pickOffer(inputs({ suggestions: [byPerson({ id: "ls_2", profile: "muon.layouts/website", spec: logs })], handled }))?.key).toBe("shared:ls_2");
  });

  it("falls back on the spec when the profile isn't here", () => {
    expect(offerOf(byAgent({ profile: "acme.kit/gone", spec: logs, title: "Logs" }), PROFILES)).toMatchObject({ title: "Logs", key: "profile:acme.kit/gone" });
    expect(offerOf(byAgent({ profile: "acme.kit/gone" }), PROFILES)).toBeNull();
  });
});

describe("suggestionsFor", () => {
  const agent = (id: string, kind: string, layoutSuggestion: LayoutItem | null, rootId = id, projectId = "p1") => ({
    info: { id, rootId, projectId, kind },
    layoutSuggestion,
  });
  const fromThread = byAgent({ id: "a" });
  const fromSub = byAgent({ id: "sub" });
  const fromContext = byAgent({ id: "c" });
  const agents = {
    t1: agent("t1", "thread", fromThread),
    s1: agent("s1", "subagent", fromSub, "t1"),
    t2: agent("t2", "thread", byAgent({ id: "other" })),
    c1: agent("c1", "context", fromContext),
    x1: agent("x1", "context", byAgent({ id: "elsewhere" }), "x1", "p2"),
  };

  it("weighs the focused thread's suggestion, then the project context agent's", () => {
    // Focused on a subagent: its thread's suggestion counts.
    expect(suggestionsFor(agents, "p1", "s1")).toEqual([fromThread, fromContext]);
    expect(suggestionsFor(agents, "p1", null)).toEqual([fromContext]);
    expect(suggestionsFor(agents, null, "t1")).toEqual([]);
  });
});

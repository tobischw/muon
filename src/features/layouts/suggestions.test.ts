import { describe, expect, it } from "vitest";
import type { LayoutSuggestion, MemberInfo, ProjectPolicy } from "@/lib/protocol";
import type { LayoutItem, TranscriptItem } from "@/store/agents";
import type { SharedProject } from "@/store/shared-projects";
import { isShownAsLayoutLine } from "./item";
import {
  ANNOUNCE_WITHIN_MS,
  announces,
  isOwn,
  isPending,
  maySuggestToEveryone,
  nextStep,
  OFFERED,
  shareThread,
  suggesterName,
  suggestionHeadline,
  transcriptLine,
  type ToastStep,
} from "./suggestions";

const NOW = 1_000_000_000;

const suggestion = (over: Partial<LayoutSuggestion> = {}): LayoutSuggestion => ({
  id: "call_1",
  profile: "muon.layouts/website",
  spec: null,
  title: "Website",
  reason: "The dev server is up",
  ...over,
});
const byAgent = (over: Partial<LayoutSuggestion> = {}, at = NOW): LayoutItem => ({ kind: "layout", suggestion: suggestion(over), person: false, key: "7", at });
const byPerson = (by: string | undefined, at = NOW): LayoutItem => ({
  kind: "layout",
  suggestion: suggestion({ id: "ls_1", profile: null, spec: { sidebar: [], main: { panels: ["thread"] } }, title: "Review", reason: "" }),
  person: true,
  ...(by ? { by } : {}),
  key: "8",
  at,
});

const member = (id: string, label: string, role: MemberInfo["role"]): MemberInfo => ({ id, label, name: label, color: 2, role }) as MemberInfo;
const project: SharedProject = {
  id: "p1",
  name: "shop",
  policy: {} as ProjectPolicy,
  members: { m_tobi: member("m_tobi", "Tobi", "owner"), m_ana: member("m_ana", "Ana", "commenter") },
  former: {},
  invites: [],
  hostRenamedTo: null,
};

describe("whose suggestion it is", () => {
  it("names the agent by its thread, and a person by name", () => {
    expect(suggesterName(byAgent(), "Landing page", null, project)).toBe("Landing page");
    // On Ana's Muon: Tobi's own Mac shares without a `by`, so it's the owner's.
    expect(suggesterName(byPerson(undefined), "Landing page", "m_ana", project)).toBe("Tobi");
    expect(suggesterName(byPerson("m_ana"), "Landing page", null, project)).toBe("Ana");
  });

  it("knows your own, which never waits for you", () => {
    expect(isOwn(byPerson("m_ana"), "m_ana", project)).toBe(true);
    expect(isOwn(byPerson(undefined), null, project)).toBe(true);
    expect(isOwn(byPerson("m_ana"), null, project)).toBe(false);
    // An agent's is nobody's own, even in the thread you started.
    expect(isOwn(byAgent(), null, project)).toBe(false);
  });

  it("says it plainly", () => {
    expect(suggestionHeadline("Tobi", "Review")).toBe("Tobi suggests a layout: Review");
    expect(transcriptLine(byAgent(), "Landing page")).toBe("Suggested a layout: Website");
    expect(transcriptLine(byPerson("m_ana"), "Ana")).toBe("Ana suggested a layout: Review");
  });
});

describe("the toast and the row's mark", () => {
  const context = { now: NOW, enabled: true, pending: true };

  it("wait for you until applied or passed on in the project", () => {
    expect(isPending(byAgent(), [], false)).toBe(true);
    expect(isPending(byAgent(), ["profile:muon.layouts/website"], false)).toBe(false);
    // A person's is answered by itself, not by an agent's of the same profile.
    expect(isPending(byPerson("m_ana"), ["profile:muon.layouts/website"], false)).toBe(true);
    expect(isPending(byPerson("m_ana"), ["shared:ls_1"], false)).toBe(false);
    expect(isPending(byPerson("m_ana"), [], true)).toBe(false);
    expect(isPending(null, [], false)).toBe(false);
  });

  it("toasts only what's new, waiting and wanted", () => {
    expect(announces(byAgent(), context)).toBe(true);
    // Caught up after Muon was away: the line and the mark are enough.
    expect(announces(byAgent({}, NOW - ANNOUNCE_WITHIN_MS - 1), context)).toBe(false);
    expect(announces(byAgent(), { ...context, pending: false })).toBe(false);
    expect(announces(byAgent(), { ...context, enabled: false })).toBe(false);
  });

  it("previews, then keeps or goes back to the offer", () => {
    const previewing = nextStep(OFFERED, { type: "preview", tabId: "project:p1" });
    expect(previewing).toEqual({ kind: "previewing", tabId: "project:p1" });
    expect(nextStep(previewing, { type: "undo" })).toEqual(OFFERED);
    expect(nextStep(previewing, { type: "keep" })).toEqual({ kind: "answered" });
    // The tab shows the preview: answering elsewhere waits for Keep or Undo.
    expect(nextStep(previewing, { type: "handledElsewhere" })).toBe(previewing);
  });

  it("closes once answered, here or anywhere else", () => {
    for (const type of ["apply", "dismiss", "handledElsewhere"] as const) {
      expect(nextStep(OFFERED, { type })).toEqual({ kind: "answered" });
    }
    const answered: ToastStep = { kind: "answered" };
    expect(nextStep(answered, { type: "preview", tabId: "t" })).toBe(answered);
    expect(nextStep(OFFERED, { type: "keep" })).toBe(OFFERED);
  });
});

describe("suggesting to everyone", () => {
  it("needs a shared project and the commenter role", () => {
    expect(maySuggestToEveryone(null)).toBe(false);
    expect(maySuggestToEveryone("viewer")).toBe(false);
    expect(maySuggestToEveryone("commenter")).toBe(true);
    expect(maySuggestToEveryone("owner")).toBe(true);
  });

  const thread = (id: string, at: number, over: { rootId?: string; kind?: string; archived?: boolean; projectId?: string } = {}) => ({
    info: { id, rootId: over.rootId ?? id, projectId: over.projectId ?? "p1", kind: over.kind ?? "thread" },
    archived: over.archived ?? false,
    activeSince: null,
    endedAt: at,
    startedAt: 0,
  });
  const agents = {
    t1: thread("t1", 10),
    t2: thread("t2", 30),
    s2: thread("s2", 40, { rootId: "t2", kind: "subagent" }),
    old: thread("old", 50, { archived: true }),
    x: thread("x", 60, { projectId: "p2" }),
  };

  it("goes in the thread in focus, else the project's latest", () => {
    expect(shareThread(agents, "p1", "s2")).toBe("t2");
    expect(shareThread(agents, "p1", "t1")).toBe("t1");
    expect(shareThread(agents, "p1", null)).toBe("t2");
    expect(shareThread(agents, "p3", null)).toBeNull();
  });
});

describe("isShownAsLayoutLine", () => {
  const call = (ok: boolean | null): TranscriptItem => ({
    kind: "tool",
    call: { id: "c1", name: "suggest_layout", title: "Suggested a layout: Website", detail: null, childAgentId: null },
    result: ok === null ? null : { callId: "c1", ok, summary: "", output: "", patch: null, images: [] },
    finishedAt: null,
    key: "1",
    at: 1,
  });

  it("lets the layout line stand for a call that suggested something", () => {
    expect(isShownAsLayoutLine(call(true))).toBe(true);
    expect(isShownAsLayoutLine(call(null))).toBe(true);
    // A refused call keeps its row, so the error shows.
    expect(isShownAsLayoutLine(call(false))).toBe(false);
  });
});

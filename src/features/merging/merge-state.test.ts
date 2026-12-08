import { describe, expect, it } from "vitest";
import type { AgentEvent, MergeRequestEnd, MergeState, Role } from "@/lib/protocol";
import {
  asksMergeFirst,
  BAR_LABELS,
  barActions,
  behindLine,
  canMergeAs,
  conflictsLine,
  isUnmerged,
  lostCommitsLine,
  mergeAsk,
  mergeFirstText,
  mergePrompt,
  mergeSummary,
  promptKey,
  readWhenFinished,
  requestEndedAfter,
  shownBar,
  unmergedLine,
  unmergedThreadsLine,
  updatable,
  type WhenFinished,
} from "./merge-state";
import { state, thread } from "./merge-fixtures";

const requested: AgentEvent = { type: "mergeRequested", target: "main" };
const asked: AgentEvent = { type: "userMessage", turn: 2, text: "Get this ready to merge into `main`: …" };
const ended = (end: MergeRequestEnd): AgentEvent => ({ type: "mergeRequestEnded", end });

/** The bar as it reads for a thread: its line, then its buttons. Null when there's none. */
function bar(merge: MergeState, role: Role | null = null, whenFinished: WhenFinished = "ask", then: AgentEvent[] = []): string | null {
  const prompt = mergePrompt(thread(merge, then), role, whenFinished);
  if (!prompt) return null;
  const waiting = prompt.kind === "waiting" ? ["Waiting for someone to merge"] : [];
  return [prompt.line, ...waiting, ...barActions(prompt).map((a) => BAR_LABELS[a])].join(" · ");
}

describe("the reducer", () => {
  it("keeps the latest comparison, and forgets it when there's nothing to compare with", () => {
    expect(thread(state({ ahead: 2 })).merge?.ahead).toBe(2);
    expect(thread(state(), [{ type: "mergeChecked", state: state({ ahead: 0 }) }]).merge?.ahead).toBe(0);
    expect(thread(state(), [{ type: "mergeChecked", state: null }]).merge).toBeNull();
  });
});

describe("wording", () => {
  it("says what isn't merged, using the real branch name", () => {
    expect(unmergedLine(state({ ahead: 1 }))).toBe("1 commit not on main");
    expect(unmergedLine(state({ ahead: 3, target: "develop" }))).toBe("3 commits not on develop");
    expect(unmergedLine(state({ ahead: 2, uncommitted: true }))).toBe("2 commits and uncommitted changes not on main");
    expect(unmergedLine(state({ ahead: 0, uncommitted: true }))).toBe("Uncommitted changes not on main");
    expect(conflictsLine(state({ conflicts: 2 }))).toBe("Conflicts with main in 2 files");
    expect(conflictsLine(state({ conflicts: 1 }))).toBe("Conflicts with main in 1 file");
    expect(behindLine(state({ behind: 2 }))).toBe("main has 2 new commits");
    expect(behindLine(state({ behind: 1 }))).toBe("main has 1 new commit");
  });

  it("warns before work is lost, and says what Done keeps", () => {
    expect(lostCommitsLine(state({ ahead: 1 }))).toBe("Its 1 commit that isn't on main will be lost.");
    expect(lostCommitsLine(state({ ahead: 4 }))).toBe("Its 4 commits that aren't on main will be lost.");
    expect(mergeFirstText("Fix login", state())).toBe("“Fix login” has 3 commits not on main. Its branch stays either way.");
    expect(mergeFirstText("Fix login", state({ conflicts: 2 }))).toBe(
      "“Fix login” has 3 commits not on main. Merging it would conflict in 2 files. Its branch stays either way.",
    );
    expect(unmergedThreadsLine(1, "main")).toBe("1 finished thread isn't merged into main");
    expect(unmergedThreadsLine(3, "main")).toBe("3 finished threads aren't merged into main");
  });

  it("asks before an extension's merge, offering it only when there's work that merges cleanly", () => {
    expect(mergeAsk("Fix login", state())).toEqual({
      heading: "Merge into main?",
      line: "“Fix login”: 3 commits not on main. Its agent gets it ready first.",
      canMerge: true,
      commitFirst: false,
    });
    expect(mergeAsk("Fix login", state({ ahead: 0, uncommitted: true }))).toMatchObject({ canMerge: true, commitFirst: true });
    // Conflicts are the agent's to resolve before Muon merges.
    expect(mergeAsk("Fix login", state({ conflicts: 2 }))).toMatchObject({
      line: "“Fix login”: 3 commits not on main. Conflicts with main in 2 files. Its agent gets it ready first.",
      canMerge: true,
    });
    expect(mergeAsk("Fix login", state({ ahead: 0 }))).toMatchObject({ heading: "Nothing to merge", canMerge: false });
    expect(mergeAsk("Fix login", null)).toMatchObject({ heading: "Nothing to merge", canMerge: false });
  });

});

describe("the bar", () => {
  it("offers Merge for finished work, Commit and merge for uncommitted changes", () => {
    expect(bar(state())).toBe("3 commits not on main · Merge · Review changes · Not yet");
    expect(bar(state({ ahead: 0, uncommitted: true }))).toBe("Uncommitted changes not on main · Commit and merge · Review changes · Not yet");
    expect(bar(state({ ahead: 0, behind: 2 }))).toBe("main has 2 new commits · Update · Not yet");
  });

  it("offers Merge for conflicts too: the agent resolves them before Muon merges", () => {
    expect(bar(state({ behind: 1, conflicts: 2 }))).toBe("Conflicts with main in 2 files · Merge · Review changes · Not yet");
  });

  it("says Preparing the merge while the agent works on it, with Cancel for those who may merge", () => {
    const working: AgentEvent = { type: "status", status: "working", activity: null };
    expect(bar(state(), null, "ask", [requested, asked, working])).toBe("Preparing the merge… · Cancel");
    expect(bar(state(), "approver", "ask", [requested, asked, working])).toBe("Preparing the merge… · Cancel");
    expect(bar(state(), "collaborator", "ask", [requested, asked, working])).toBe("Preparing the merge…");
    // Asked from the Changes panel with Don't ask on: it's still the user's merge.
    expect(bar(state(), null, "never", [requested])).toBe("Preparing the merge… · Cancel");
  });

  it("goes back to normal once the merge is done or dropped", () => {
    expect(bar(state({ ahead: 0 }), null, "ask", [requested, asked, ended({ kind: "merged", head: "def" })])).toBeNull();
    const dropped = ended({ kind: "dropped", reason: "cancelled" });
    expect(bar(state(), null, "ask", [requested, dropped])).toBe("3 commits not on main · Merge · Review changes · Not yet");
  });

  it("says what's left when the agent's turn ends unmerged, offering Merge anyway only without conflicts", () => {
    const left = (end: Partial<Extract<MergeRequestEnd, { kind: "left" }>> = {}) => [requested, asked, ended({ kind: "left", ...end })];
    expect(bar(state({ behind: 1, conflicts: 2 }), null, "ask", left())).toBe("Still conflicts with main in 2 files · Ask again · Review changes · Not yet");
    expect(bar(state(), null, "ask", left({ notReady: "the auth tests fail" }))).toBe(
      "Not ready: the auth tests fail · Ask again · Merge anyway · Review changes · Not yet",
    );
    expect(bar(state(), null, "ask", left({ notReady: "" }))).toBe("Not ready · Ask again · Merge anyway · Review changes · Not yet");
    expect(bar(state({ uncommitted: true }), null, "ask", left())).toBe("Uncommitted changes left · Ask again · Merge anyway · Review changes · Not yet");
    // Only uncommitted work: nothing committed to merge anyway.
    expect(bar(state({ ahead: 0, uncommitted: true }), null, "ask", left())).toBe("Uncommitted changes left · Ask again · Review changes · Not yet");
    expect(bar(state(), null, "ask", left({ error: "the pre-merge hook failed" }))).toBe(
      "Couldn't merge: the pre-merge hook failed · Ask again · Merge anyway · Review changes · Not yet",
    );
    expect(bar(state(), "collaborator", "ask", left({ notReady: "tests" }))).toBe("Not ready: tests · Review changes · Not yet");
    // Ready after all (the user committed, say): Merge as usual.
    expect(bar(state(), null, "ask", left())).toBe("3 commits not on main · Merge · Review changes · Not yet");
  });

  it("forgets what was left once the user writes to the thread again", () => {
    const left = ended({ kind: "left", notReady: "tests" });
    const again: AgentEvent = { type: "userMessage", turn: 3, text: "Fix the tests" };
    const idle: AgentEvent = { type: "status", status: "idle", activity: null };
    expect(bar(state(), null, "ask", [requested, asked, left, again, idle])).toBe("3 commits not on main · Merge · Review changes · Not yet");
  });

  it("leaves merging to approvers in shared projects", () => {
    expect(bar(state(), "collaborator")).toBe("3 commits not on main · Waiting for someone to merge · Review changes · Not yet");
    expect(bar(state({ behind: 1, conflicts: 1 }), "viewer")).toBe("3 commits not on main · Waiting for someone to merge · Review changes · Not yet");
    expect(bar(state({ behind: 1, conflicts: 1 }), "approver")).toBe("Conflicts with main in 1 file · Merge · Review changes · Not yet");
  });

  it("says nothing about merging when told not to ask, but still offers Update", () => {
    expect(bar(state(), null, "never")).toBeNull();
    // The agent brings main in and resolves the conflicts.
    expect(bar(state({ behind: 1, conflicts: 2 }), null, "never")).toBe("main has 1 new commit · Update · Not yet");
  });
});

describe("mergePrompt", () => {
  it("offers Merge when a finished thread is ahead with no conflicts", () => {
    expect(mergePrompt(thread(state()), null, "ask")).toEqual({ kind: "merge", line: "3 commits not on main", commitFirst: false });
    // Behind as well doesn't stop a clean merge.
    expect(mergePrompt(thread(state({ behind: 2 })), null, "ask")?.kind).toBe("merge");
  });

  it("commits first when there are uncommitted changes", () => {
    expect(mergePrompt(thread(state({ ahead: 0, uncommitted: true })), null, "ask")).toEqual({
      kind: "merge",
      line: "Uncommitted changes not on main",
      commitFirst: true,
    });
  });

  it("offers Merge with conflicts, and when git is too old to tell", () => {
    const conflicted = thread(state({ behind: 2, conflicts: 2 }));
    expect(mergePrompt(conflicted, null, "ask")).toEqual({ kind: "merge", line: "Conflicts with main in 2 files", commitFirst: false });
    expect(mergePrompt(thread(state({ behind: 1, conflicts: undefined })), null, "ask")?.kind).toBe("merge");
  });

  it("still shows an older log's conflict line in the transcript", () => {
    const sent: AgentEvent = { type: "conflictsSentToAgent", targetHead: "fff", message: "Conflicts with main in 2 files: asked the agent to resolve them" };
    const old = thread(state({ behind: 2, conflicts: 2 }), [sent]);
    expect(old.transcript.at(-1)).toMatchObject({ kind: "notice", message: "Conflicts with main in 2 files: asked the agent to resolve them" });
  });

  it("tells those who can't merge that an approver will", () => {
    expect(mergePrompt(thread(state()), "collaborator", "ask")).toEqual({ kind: "waiting", line: "3 commits not on main" });
    expect(mergePrompt(thread(state({ ahead: 0, behind: 2 })), "collaborator", "ask")).toBeNull();
  });

  it("offers Update when there's nothing to merge but the project's branch moved on", () => {
    expect(mergePrompt(thread(state({ ahead: 0, behind: 2 })), null, "ask")).toEqual({ kind: "update", line: "main has 2 new commits" });
    // Don't ask is about merging: Update still shows.
    expect(mergePrompt(thread(state({ ahead: 0, behind: 2 })), null, "never")?.kind).toBe("update");
  });

  it("says nothing while it works, in Done, with work queued, when told not to ask, or when even", () => {
    expect(mergePrompt(thread(state(), [{ type: "status", status: "working", activity: null }]), null, "ask")).toBeNull();
    expect(mergePrompt(thread(state(), [{ type: "archived", archived: true, automatic: false }]), null, "ask")).toBeNull();
    const queued: AgentEvent = { type: "messageQueued", messageId: "m1", text: "more", mode: "queue" };
    expect(mergePrompt(thread(state(), [queued]), null, "ask")).toBeNull();
    expect(mergePrompt(thread(state()), null, "never")).toBeNull();
    expect(mergePrompt(thread(state({ ahead: 0 })), null, "ask")).toBeNull();
    expect(mergePrompt(thread(null), null, "ask")).toBeNull();
  });

  it("comes first, then Done with this thread?, then Update", () => {
    const merge = mergePrompt(thread(state()), null, "ask");
    const update = mergePrompt(thread(state({ ahead: 0, behind: 1 })), null, "ask");
    expect(shownBar(merge, true)).toBe("merge");
    expect(shownBar(update, true)).toBe("done");
    expect(shownBar(update, false)).toBe("update");
    expect(shownBar(null, true)).toBe("done");
    expect(shownBar(null, false)).toBeNull();
  });

  it("holds Not yet until anything about the branch changes", () => {
    expect(promptKey(state())).toBe(promptKey(state()));
    expect(promptKey(state())).not.toBe(promptKey(state({ head: "def" })));
    expect(promptKey(state())).not.toBe(promptKey(state({ behind: 1 })));
  });
});

describe("waiting for a merge", () => {
  it("hears how a request that ended after the click went", () => {
    const merged = thread(state(), [requested, ended({ kind: "merged", head: "def" })]);
    const seq = merged.mergeRequest!.seq;
    expect(requestEndedAfter(merged, 0)).toBe(true);
    expect(requestEndedAfter(merged, seq)).toBeNull();
    expect(requestEndedAfter(thread(state(), [requested]), 0)).toBeNull();
    expect(requestEndedAfter(thread(state(), [requested, ended({ kind: "left" })]), 0)).toBe(false);
    expect(requestEndedAfter(undefined, 0)).toBe(false);
  });
});

describe("moving to Done", () => {
  it("asks Merge first? once per commit of the branch", () => {
    const unmerged = thread(state());
    expect(asksMergeFirst(unmerged, true, "ask", undefined)).toBe(true);
    expect(asksMergeFirst(unmerged, true, "ask", "abc")).toBe(false);
    expect(asksMergeFirst(thread(state({ head: "def" })), true, "ask", "abc")).toBe(true);
    expect(asksMergeFirst(unmerged, false, "ask", undefined)).toBe(false);
    expect(asksMergeFirst(unmerged, true, "never", undefined)).toBe(false);
    expect(asksMergeFirst(thread(state({ ahead: 0, behind: 2 })), true, "ask", undefined)).toBe(false);
    // A merge is on its way already.
    expect(asksMergeFirst(thread(state(), [requested]), true, "ask", undefined)).toBe(false);
  });
});

describe("a project's threads", () => {
  it("counts finished and done threads with unmerged work, and those Update can bring in", () => {
    const threads = [
      thread(state({ ahead: 2 }), [], { id: "t1" }),
      thread(state({ ahead: 1 }), [{ type: "archived", archived: true, automatic: true }], { id: "t2" }),
      thread(state({ ahead: 1 }), [{ type: "status", status: "working", activity: null }], { id: "t3" }),
      thread(state({ ahead: 0, behind: 2 }), [], { id: "t4" }),
      thread(state({ ahead: 1, behind: 2, conflicts: 1 }), [], { id: "t5" }),
      thread(state({ ahead: 0, behind: 2, uncommitted: true }), [], { id: "t6" }),
      thread(state({ ahead: 0, behind: 2 }), [{ type: "status", status: "working", activity: null }], { id: "t7" }),
    ];
    expect(threads.filter(isUnmerged).map((t) => t.info.id)).toEqual(["t1", "t2", "t3", "t5"]);
    expect(mergeSummary(threads, "p1")).toEqual({ unmerged: 3, target: "main", updatable: 3 });
    // Their agents resolve conflicts and commit; only working threads wait.
    expect(updatable(threads).map((t) => t.info.id)).toEqual(["t4", "t5", "t6"]);
    expect(mergeSummary(threads, "other")).toEqual({ unmerged: 0, target: "", updatable: 0 });
  });
});

describe("settings and roles", () => {
  it("reads the setting as Ask unless it says Don't ask, the retired automatic merging included", () => {
    expect(readWhenFinished("merge")).toBe("ask");
    expect(readWhenFinished("never")).toBe("never");
    expect(readWhenFinished("ask")).toBe("ask");
    expect(readWhenFinished(42)).toBe("ask");
  });

  it("lets approvers and up merge in shared projects, and everyone in their own", () => {
    expect(canMergeAs(null)).toBe(true);
    expect(canMergeAs("owner")).toBe(true);
    expect(canMergeAs("approver")).toBe(true);
    expect(canMergeAs("collaborator")).toBe(false);
    expect(canMergeAs("viewer")).toBe(false);
  });

});

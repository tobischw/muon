import { describe, expect, it } from "vitest";
import type { AgentEvent, MergeState, Role } from "@/lib/protocol";
import {
  asksMergeFirst,
  BAR_LABELS,
  barActions,
  behindLine,
  canMergeAs,
  canSendAs,
  conflictedThreadsLine,
  conflictsLine,
  conflictsNotice,
  isUnmerged,
  lostCommitsLine,
  mergeAsk,
  mergeFirstText,
  mergePrompt,
  mergeSummary,
  promptKey,
  readWhenFinished,
  shownBar,
  unmergedLine,
  unmergedThreadsLine,
  unresolvedLine,
  updatable,
  type WhenFinished,
} from "./merge-state";
import { state, thread } from "./merge-fixtures";

/** The bar as it reads for a finished thread: its line, then its buttons. Null when there's none. */
function bar(merge: MergeState, role: Role | null = null, whenFinished: WhenFinished = "ask"): string | null {
  const prompt = mergePrompt(thread(merge), role, whenFinished);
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
    expect(unresolvedLine(state({ conflicts: 2 }))).toBe("The agent couldn't resolve conflicts with main in 2 files");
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
    expect(mergeAsk("Fix login", state())).toEqual({ heading: "Merge into main?", line: "“Fix login”: 3 commits not on main.", canMerge: true, commitFirst: false });
    expect(mergeAsk("Fix login", state({ ahead: 0, uncommitted: true }))).toMatchObject({ canMerge: true, commitFirst: true });
    expect(mergeAsk("Fix login", state({ conflicts: 2 }))).toMatchObject({
      line: "Conflicts with main in 2 files. Ask its agent to resolve them first.",
      canMerge: false,
    });
    expect(mergeAsk("Fix login", state({ ahead: 0 }))).toMatchObject({ heading: "Nothing to merge", canMerge: false });
    expect(mergeAsk("Fix login", null)).toMatchObject({ heading: "Nothing to merge", canMerge: false });
  });

  it("says when Merge or Update ran into conflicts, and whether the agent has them now", () => {
    expect(conflictsNotice({ kind: "conflicts", target: "main", conflicts: 2, asked: true })).toEqual({
      title: "Conflicts with main in 2 files",
      description: "Asked the agent to resolve them.",
    });
    expect(conflictsNotice({ kind: "conflicts", target: "develop", conflicts: 1, asked: false })).toEqual({
      title: "Conflicts with develop in 1 file",
    });
    expect(conflictedThreadsLine(1, "main")).toBe("1 thread conflicts with main");
    expect(conflictedThreadsLine(2, "main")).toBe("2 threads conflict with main");
  });
});

describe("the bar", () => {
  it("offers Merge for finished work, Commit and merge for uncommitted changes", () => {
    expect(bar(state())).toBe("3 commits not on main · Merge · Review changes · Not yet");
    expect(bar(state({ ahead: 0, uncommitted: true }))).toBe("Uncommitted changes not on main · Commit and merge · Review changes · Not yet");
    expect(bar(state({ ahead: 0, behind: 2 }))).toBe("main has 2 new commits · Update · Not yet");
  });

  it("keeps Ask the agent to fix for conflicts, and says when the agent couldn't resolve them", () => {
    expect(bar(state({ behind: 1, conflicts: 2 }))).toBe("Conflicts with main in 2 files · Ask the agent to fix · Review changes · Not yet");
    expect(bar(state({ behind: 1, conflicts: 2, unresolved: true }))).toBe(
      "The agent couldn't resolve conflicts with main in 2 files · Ask the agent to fix · Review changes · Not yet",
    );
    // Resolved: Merge is back, for the user to click.
    expect(bar(state({ ahead: 4, conflicts: 0 }))).toBe("4 commits not on main · Merge · Review changes · Not yet");
  });

  it("leaves merging to approvers, and asking the agent to collaborators, in shared projects", () => {
    expect(bar(state(), "collaborator")).toBe("3 commits not on main · Waiting for someone to merge · Review changes · Not yet");
    const conflicted = state({ behind: 1, conflicts: 1 });
    expect(bar(conflicted, "collaborator")).toBe("Conflicts with main in 1 file · Ask the agent to fix · Review changes · Not yet");
    expect(bar(conflicted, "viewer")).toBe("Conflicts with main in 1 file · Review changes · Not yet");
    expect(bar(conflicted, "approver")).toBe("Conflicts with main in 1 file · Ask the agent to fix · Review changes · Not yet");
  });

  it("says nothing about merging when told not to ask, but still offers Update", () => {
    expect(bar(state(), null, "never")).toBeNull();
    // Update would run into the conflicts and hand them to the agent.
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

  it("keeps Ask the agent to fix for conflicts, and offers Merge once they're resolved", () => {
    const conflicted = thread(state({ behind: 2, conflicts: 2 }));
    expect(mergePrompt(conflicted, null, "ask")).toEqual({ kind: "conflicts", line: "Conflicts with main in 2 files", ask: true });
    // The agent's turn ends with them gone: the user merges.
    const resolved = thread(state({ behind: 2, conflicts: 2 }), [{ type: "mergeChecked", state: state({ ahead: 4, head: "def" }) }]);
    expect(mergePrompt(resolved, null, "ask")?.kind).toBe("merge");
    // Too old a git to tell: Merge, which hands conflicts to the agent if it meets them.
    expect(mergePrompt(thread(state({ behind: 1, conflicts: undefined })), null, "ask")?.kind).toBe("merge");
  });

  it("never shows while the agent works on the conflicts it was asked about", () => {
    const sent: AgentEvent = { type: "conflictsSentToAgent", targetHead: "fff", message: "Conflicts with main in 2 files: asked the agent to resolve them" };
    const working: AgentEvent = { type: "status", status: "working", activity: null };
    const asked = thread(state({ behind: 2, conflicts: 2 }), [sent, working]);
    expect(mergePrompt(asked, null, "ask")).toBeNull();
    expect(asked.transcript.at(-1)).toMatchObject({ kind: "notice", message: "Conflicts with main in 2 files: asked the agent to resolve them" });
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

describe("moving to Done", () => {
  it("asks Merge first? once per commit of the branch", () => {
    const unmerged = thread(state());
    expect(asksMergeFirst(unmerged, true, "ask", undefined)).toBe(true);
    expect(asksMergeFirst(unmerged, true, "ask", "abc")).toBe(false);
    expect(asksMergeFirst(thread(state({ head: "def" })), true, "ask", "abc")).toBe(true);
    expect(asksMergeFirst(unmerged, false, "ask", undefined)).toBe(false);
    expect(asksMergeFirst(unmerged, true, "never", undefined)).toBe(false);
    expect(asksMergeFirst(thread(state({ ahead: 0, behind: 2 })), true, "ask", undefined)).toBe(false);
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
    ];
    expect(threads.filter(isUnmerged).map((t) => t.info.id)).toEqual(["t1", "t2", "t3", "t5"]);
    expect(mergeSummary(threads, "p1")).toEqual({ unmerged: 3, target: "main", updatable: 1 });
    expect(updatable(threads).map((t) => t.info.id)).toEqual(["t4"]);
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

  it("lets collaborators and up ask the agent to fix conflicts", () => {
    expect(canSendAs(null)).toBe(true);
    expect(canSendAs("collaborator")).toBe(true);
    expect(canSendAs("commenter")).toBe(false);
    expect(canSendAs("viewer")).toBe(false);
  });
});

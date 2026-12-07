import { describe, expect, it } from "vitest";
import type { AgentEvent } from "@/lib/protocol";
import {
  asksMergeFirst,
  behindLine,
  canMergeAs,
  conflictsLine,
  fixConflictsMessage,
  isUnmerged,
  lostCommitsLine,
  mergeFirstText,
  mergePrompt,
  mergeSummary,
  promptKey,
  readWhenFinished,
  shownBar,
  unmergedLine,
  unmergedThreadsLine,
  updatable,
} from "./merge-state";
import { state, thread } from "./merge-fixtures";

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

  it("asks the agent to resolve conflicts in its own worktree, never in the checkout", () => {
    const message = fixConflictsMessage(state({ conflicts: 2, target: "develop" }));
    expect(message).toContain("conflict in 2 files");
    expect(message).toContain("Merge `develop` into your branch here in your worktree");
    expect(message).toContain("Don't touch the project's own checkout");
  });
});

describe("mergePrompt", () => {
  it("offers Merge when a finished thread is ahead with no conflicts", () => {
    expect(mergePrompt(thread(state()), true, "ask")).toEqual({ kind: "merge", line: "3 commits not on main", commitFirst: false });
    // Behind as well doesn't stop a clean merge.
    expect(mergePrompt(thread(state({ behind: 2 })), true, "ask")?.kind).toBe("merge");
    // Automatic merging falls back to asking when it couldn't.
    expect(mergePrompt(thread(state()), true, "merge")?.kind).toBe("merge");
  });

  it("commits first when there are uncommitted changes", () => {
    expect(mergePrompt(thread(state({ ahead: 0, uncommitted: true })), true, "ask")).toEqual({
      kind: "merge",
      line: "Uncommitted changes not on main",
      commitFirst: true,
    });
  });

  it("asks the agent when merging would conflict, and merges once it's resolved", () => {
    const conflicted = thread(state({ behind: 2, conflicts: 2 }));
    expect(mergePrompt(conflicted, true, "ask")).toEqual({ kind: "conflicts", line: "Conflicts with main in 2 files" });
    const resolved = thread(state({ behind: 2, conflicts: 2 }), [{ type: "mergeChecked", state: state({ ahead: 4, head: "def" }) }]);
    expect(mergePrompt(resolved, true, "ask")?.kind).toBe("merge");
    // Too old a git to tell: Merge, which undoes itself on a conflict.
    expect(mergePrompt(thread(state({ behind: 1, conflicts: undefined })), true, "ask")?.kind).toBe("merge");
  });

  it("tells those who can't merge that an approver will", () => {
    expect(mergePrompt(thread(state()), false, "ask")).toEqual({ kind: "waiting", line: "3 commits not on main" });
    expect(mergePrompt(thread(state({ ahead: 0, behind: 2 })), false, "ask")).toBeNull();
  });

  it("offers Update when there's nothing to merge but the project's branch moved on", () => {
    expect(mergePrompt(thread(state({ ahead: 0, behind: 2 })), true, "ask")).toEqual({ kind: "update", line: "main has 2 new commits" });
    // Don't ask is about merging: Update still shows.
    expect(mergePrompt(thread(state({ ahead: 0, behind: 2 })), true, "never")?.kind).toBe("update");
  });

  it("says nothing while it works, in Done, with work queued, when told not to ask, or when even", () => {
    expect(mergePrompt(thread(state(), [{ type: "status", status: "working", activity: null }]), true, "ask")).toBeNull();
    expect(mergePrompt(thread(state(), [{ type: "archived", archived: true, automatic: false }]), true, "ask")).toBeNull();
    const queued: AgentEvent = { type: "messageQueued", messageId: "m1", text: "more", mode: "queue" };
    expect(mergePrompt(thread(state(), [queued]), true, "ask")).toBeNull();
    expect(mergePrompt(thread(state()), true, "never")).toBeNull();
    expect(mergePrompt(thread(state({ ahead: 0 })), true, "ask")).toBeNull();
    expect(mergePrompt(thread(null), true, "ask")).toBeNull();
  });

  it("comes first, then Done with this thread?, then Update", () => {
    const merge = mergePrompt(thread(state()), true, "ask");
    const update = mergePrompt(thread(state({ ahead: 0, behind: 1 })), true, "ask");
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
  it("reads the setting as Ask unless it says otherwise", () => {
    expect(readWhenFinished("merge")).toBe("merge");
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

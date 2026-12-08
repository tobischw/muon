import { describe, expect, it } from "vitest";
import {
  NO_DISK_CHANGES,
  NOTHING_SHOWN,
  applyFilesChanged,
  checkoutDiskVersion,
  countView,
  fileDiskVersion,
  watchList,
  worktreeDiskVersion,
  type DiskChanges,
  type FilesChanged,
} from "./disk-changes";

const inThread = (threadId: string, paths?: string[]): FilesChanged => ({ type: "filesChanged", threadId, paths });
const inProject = (projectId: string): FilesChanged => ({ type: "filesChanged", projectId });

function heard(...events: FilesChanged[]): DiskChanges {
  return events.reduce(applyFilesChanged, NO_DISK_CHANGES);
}

describe("disk change versions", () => {
  it("move a thread's views with every change in it, and no one else's", () => {
    const state = heard(inThread("t1", ["a.ts"]), inThread("t1"), inThread("t2", ["b.ts"]));
    expect(worktreeDiskVersion(state, "t1")).toBe(2);
    expect(worktreeDiskVersion(state, "t2")).toBe(1);
    expect(worktreeDiskVersion(state, "t3")).toBe(0);
    expect(checkoutDiskVersion(state, "p1")).toBe(0);
  });

  it("move a project's checkout views on their own", () => {
    const state = heard(inProject("p1"), inProject("p1"), inThread("t1", ["a.ts"]));
    expect(checkoutDiskVersion(state, "p1")).toBe(2);
    expect(checkoutDiskVersion(state, "p2")).toBe(0);
    expect(worktreeDiskVersion(state, "t1")).toBe(1);
  });

  it("reload a file's preview only when its own path changed", () => {
    const opened = heard(inThread("t1", ["a.ts"]));
    const before = fileDiskVersion(opened, "t1", "a.ts");
    expect(before).toBeGreaterThan(0);

    const others = applyFilesChanged(opened, inThread("t1", ["b.ts", "src/a.ts"]));
    expect(fileDiskVersion(others, "t1", "a.ts")).toBe(before);
    expect(fileDiskVersion(others, "t1", "b.ts")).toBeGreaterThan(0);

    const again = applyFilesChanged(others, inThread("t1", ["a.ts"]));
    expect(fileDiskVersion(again, "t1", "a.ts")).toBeGreaterThan(before);
    // The same path in another thread's worktree is another file.
    expect(fileDiskVersion(again, "t2", "a.ts")).toBe(0);
  });

  it("reload every preview of the thread when a change doesn't say which files", () => {
    const state = heard(inThread("t1", ["a.ts"]), inThread("t1", ["b.ts"]));
    const unlisted = applyFilesChanged(state, inThread("t1"));
    expect(fileDiskVersion(unlisted, "t1", "a.ts")).toBeGreaterThan(fileDiskVersion(state, "t1", "a.ts"));
    expect(fileDiskVersion(unlisted, "t1", "never-named.ts")).toBeGreaterThan(0);
  });

  it("never go back, even once too many paths were named to remember", () => {
    let state = heard(inThread("t1", ["a.ts"]));
    let last = fileDiskVersion(state, "t1", "a.ts");
    for (let n = 0; n < 30; n++) {
      const paths = Array.from({ length: 100 }, (_, i) => `f${n}-${i}.ts`);
      state = applyFilesChanged(state, inThread("t1", paths));
      const now = fileDiskVersion(state, "t1", "a.ts");
      expect(now).toBeGreaterThanOrEqual(last);
      last = now;
    }
    // Forgetting the names counted as a change to every file.
    expect(last).toBeGreaterThan(1);
  });
});

describe("watched folders", () => {
  it("are those at least one view shows, in a stable order", () => {
    let shown = countView(NOTHING_SHOWN, "threads", "t2", 1);
    shown = countView(shown, "threads", "t1", 1);
    shown = countView(shown, "threads", "t1", 1);
    shown = countView(shown, "projects", "p1", 1);
    expect(watchList(shown)).toEqual({ threads: ["t1", "t2"], projects: ["p1"] });

    shown = countView(shown, "threads", "t1", -1);
    expect(watchList(shown).threads).toEqual(["t1", "t2"]);
    shown = countView(shown, "threads", "t1", -1);
    shown = countView(shown, "projects", "p1", -1);
    expect(watchList(shown)).toEqual({ threads: ["t2"], projects: [] });
  });
});

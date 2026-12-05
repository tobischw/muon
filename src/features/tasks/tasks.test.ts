import { describe, expect, it } from "vitest";
import type { Task, TaskStatus } from "@/lib/protocol";
import { formatProgress, headlineTask, moveOp, nextStatus, taskProgress } from "./tasks";

function task(id: number, status: TaskStatus = "pending"): Task {
  return { id, title: `T${id}`, detail: null, status, note: null };
}

describe("progress", () => {
  it("counts done tasks out of those still planned", () => {
    const tasks = [task(1, "done"), task(2, "in_progress"), task(3, "cancelled"), task(4)];
    expect(taskProgress(tasks)).toEqual({ done: 1, total: 3 });
    expect(formatProgress(tasks)).toBe("1/3");
    expect(formatProgress([])).toBeNull();
  });
});

describe("headlineTask", () => {
  it("prefers the task in progress, then a blocked one, then the next pending one", () => {
    expect(headlineTask([task(1, "done"), task(2), task(3, "in_progress")])?.id).toBe(3);
    expect(headlineTask([task(1), task(2, "blocked")])?.id).toBe(2);
    expect(headlineTask([task(1, "done"), task(2)])?.id).toBe(2);
    expect(headlineTask([task(1, "done"), task(2, "cancelled")])).toBeNull();
  });
});

describe("nextStatus", () => {
  it("cycles pending, in progress and done, and reopens the rest", () => {
    expect(nextStatus("pending")).toBe("in_progress");
    expect(nextStatus("in_progress")).toBe("done");
    expect(nextStatus("done")).toBe("pending");
    expect(nextStatus("blocked")).toBe("pending");
    expect(nextStatus("cancelled")).toBe("pending");
  });
});

describe("moveOp", () => {
  const ids = [1, 2, 3, 4];

  it("moves before a task, or after it (before the next one, or to the end)", () => {
    expect(moveOp(ids, 4, 2, "before")).toEqual({ op: "move", id: 4, before: 2 });
    expect(moveOp(ids, 1, 2, "after")).toEqual({ op: "move", id: 1, before: 3 });
    expect(moveOp(ids, 1, 4, "after")).toEqual({ op: "move", id: 1 });
  });

  it("does nothing when the task would land where it is", () => {
    expect(moveOp(ids, 2, 2, "before")).toBeNull();
    expect(moveOp(ids, 2, 3, "before")).toBeNull();
    expect(moveOp(ids, 3, 2, "after")).toBeNull();
    expect(moveOp(ids, 4, 4, "after")).toBeNull();
    expect(moveOp(ids, 9, 1, "before")).toBeNull();
  });
});

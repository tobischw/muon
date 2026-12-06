import { describe, expect, it } from "vitest";
import { createdMessage, existsMessage } from "./create-branch";

describe("existsMessage", () => {
  it("offers to move only the thread's own branch", () => {
    expect(existsMessage("feature/x", { kind: "exists", local: false, remote: true, movable: true })).toBe(
      "feature/x already exists on origin, made from this thread. Move it to the thread's latest commit?",
    );
    expect(existsMessage("main", { kind: "exists", local: true, remote: true, movable: false })).toBe(
      "main already exists on origin and on this Mac. Pick another name.",
    );
    expect(existsMessage("topic", { kind: "exists", local: true, remote: false, movable: false })).toBe("topic already exists on this Mac. Pick another name.");
  });
});

describe("createdMessage", () => {
  it("says where the branch went", () => {
    expect(createdMessage({ kind: "created", name: "feature/x", sha: "abc", pushedTo: "origin", local: false })).toBe("Pushed feature/x to origin");
    expect(createdMessage({ kind: "created", name: "feature/x", sha: "abc", local: true })).toBe("Made feature/x on this Mac");
    expect(createdMessage({ kind: "created", name: "feature/x", sha: "abc", pushedTo: "origin", local: true })).toBe(
      "Pushed feature/x to origin and made it on this Mac",
    );
  });
});

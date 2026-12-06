import { describe, expect, it } from "vitest";
import type { Attachment } from "@/lib/protocol";
import { pendingActions } from "./pending-actions";

const plain = { attachments: [] };
const withFile = { attachments: [{} as Attachment] };

describe("pendingActions", () => {
  it("offers interrupting only while the agent works", () => {
    expect(pendingActions("working", plain)).toEqual(["interrupt", "edit", "cancel"]);
    expect(pendingActions("thinking", plain)).toContain("interrupt");
    expect(pendingActions("waiting", plain)).toContain("interrupt");
    expect(pendingActions("idle", plain)).toEqual(["edit", "cancel"]);
    expect(pendingActions("cancelled", plain)).not.toContain("interrupt");
  });

  it("keeps interrupting but not editing for a message with attachments", () => {
    expect(pendingActions("working", withFile)).toEqual(["interrupt", "cancel"]);
  });

  it("leaves someone else's message to them, apart from an approver cancelling it", () => {
    expect(pendingActions("working", plain, "theirs")).toEqual([]);
    expect(pendingActions("working", plain, "theirs, you approve")).toEqual(["cancel"]);
  });
});

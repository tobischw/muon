// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import type { AgentInfo } from "@/lib/protocol";
import { useDrafts } from "@/features/chat/drafts-store";
import { pickStep } from "./actions";
import { useNextSteps } from "./next-steps-store";

const info = { id: "t1", projectId: "p1" } as AgentInfo;

describe("picking a request", () => {
  it("clears the row for the turn and puts the request in the composer to edit", () => {
    pickStep(info, 3, { kind: "prompt", label: "Deploy to staging", text: "Deploy to staging" }, false);
    expect(useNextSteps.getState().cleared.t1).toBe(3);
    expect(useDrafts.getState().drafts.t1).toBe("Deploy to staging");
    expect(useDrafts.getState().restored.t1).toBe(1);
  });
});

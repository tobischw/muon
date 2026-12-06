import { describe, expect, it } from "vitest";
import type { ExtensionSummary } from "@/lib/protocol";
import { guardNotices } from "./guard-off";

const extension = (overrides: Partial<ExtensionSummary>): ExtensionSummary => ({
  id: "muon.guardrails",
  version: "1.0.0",
  displayName: "Guardrails",
  description: "",
  icon: null,
  categories: [],
  source: { kind: "bundled" },
  status: "active",
  enabledGlobally: true,
  projectOverride: null,
  problems: [],
  runtimeProblems: [],
  update: null,
  reloadedAt: null,
  pendingPermissions: [],
  byOrganization: false,
  contributes: ["hooks"],
  guardOff: null,
  ...overrides,
});

describe("guardNotices", () => {
  it("says which guard is off, why, and what fixes it", () => {
    const off = extension({ guardOff: { reason: "node isn't installed", runtime: "node" } });
    expect(guardNotices([extension({ id: "muon.git", displayName: "Git" }), off])).toEqual([
      {
        extensionId: "muon.guardrails",
        text: "Guardrails can't run: node isn't installed. What it checks is blocked; the rest runs unchecked.",
        runtime: "node",
      },
    ]);
  });

  it("offers no setup when no runtime would fix it", () => {
    const [notice] = guardNotices([extension({ guardOff: { reason: "timed out after 10 s", runtime: null } })]);
    expect(notice.runtime).toBeNull();
  });

  it("stays quiet for a guard that's turned off", () => {
    const guardOff = { reason: "node isn't installed", runtime: "node" };
    expect(guardNotices([extension({ guardOff, status: "disabled" })])).toEqual([]);
  });
});

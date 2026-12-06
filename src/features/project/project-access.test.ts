import { describe, expect, it } from "vitest";
import type { Role, RunnerSummary } from "@/lib/protocol";
import type { Computer } from "@/features/multiplayer/people";
import { projectAccess } from "./project-access";

const runner = { id: "r_tobi" } as RunnerSummary;
const thisMac: Computer = { name: "This Mac", mine: true, offline: false, runner: { id: "local" } as RunnerSummary };
const tobisMac: Computer = { name: "Tobi's Mac", mine: false, offline: false, runner };

describe("projectAccess", () => {
  it("allows everything in a project nobody shares, private memory included", () => {
    expect(projectAccess(null, null)).toEqual({
      editContext: true,
      buildContext: true,
      stopBuild: true,
      editMemory: true,
      privateMemory: true,
    });
  });

  it("leaves the owner everything but private memory once they share", () => {
    expect(projectAccess(thisMac, "owner")).toEqual({
      editContext: true,
      buildContext: true,
      stopBuild: true,
      editMemory: true,
      privateMemory: false,
    });
  });

  it("lets members below admin read only, and collaborators stop a build", () => {
    for (const role of ["viewer", "commenter"] as const) {
      expect(projectAccess(tobisMac, role)).toEqual({
        editContext: false,
        buildContext: false,
        stopBuild: false,
        editMemory: false,
        privateMemory: false,
      });
    }
    for (const role of ["collaborator", "approver"] as const) {
      const access = projectAccess(tobisMac, role);
      expect(access.stopBuild).toBe(true);
      expect(access.editContext || access.editMemory).toBe(false);
    }
  });

  it("lets admins edit the document and shared memory, but not start a build on the host's keys", () => {
    for (const role of ["admin", "owner"] as Role[]) {
      expect(projectAccess(tobisMac, role)).toEqual({
        editContext: true,
        buildContext: false,
        stopBuild: true,
        editMemory: true,
        privateMemory: false,
      });
    }
  });

  it("allows nothing while your role isn't known yet", () => {
    const access = projectAccess(tobisMac, null);
    expect(Object.values(access).some(Boolean)).toBe(false);
  });
});

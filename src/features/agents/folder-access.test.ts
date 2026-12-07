import { describe, expect, it } from "vitest";
import type { RunnerSummary } from "@/lib/protocol";
import type { Computer } from "@/features/multiplayer/people";
import { folderAccess } from "./folder-access";

const thisMac: Computer = { name: "This Mac", mine: true, offline: false, runner: { id: "local" } as RunnerSummary };
const tobisMac: Computer = { name: "Tobi's Mac", mine: false, offline: false, runner: { id: "r_tobi" } as RunnerSummary };

describe("folderAccess", () => {
  it("allows everything on your own Mac, shared or not", () => {
    expect(folderAccess(null, null)).toEqual({ edit: true, group: true });
    expect(folderAccess(thisMac, "owner")).toEqual({ edit: true, group: true });
  });

  it("lets collaborators and up change a joined project's folders, never group them", () => {
    for (const role of ["collaborator", "approver", "admin"] as const) {
      expect(folderAccess(tobisMac, role)).toEqual({ edit: true, group: false });
    }
  });

  it("leaves viewers and commenters looking", () => {
    for (const role of ["viewer", "commenter", null] as const) {
      expect(folderAccess(tobisMac, role)).toEqual({ edit: false, group: false });
    }
  });
});

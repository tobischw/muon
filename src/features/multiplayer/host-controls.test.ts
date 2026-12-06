import { describe, expect, it } from "vitest";
import type { MemberInfo, Role, RunnerSummary } from "@/lib/protocol";
import { canStopSharing, hostNoticeLine, personActions, removeConfirm, stopSharingConfirm } from "./host-controls";
import type { Computer } from "./people";

const person = (role: Role): MemberInfo => ({ id: `m_${role}`, label: "Ana", name: "Ana", color: 2, role });

describe("personActions", () => {
  it("lets the owner disconnect and remove anyone but themselves", () => {
    for (const role of ["viewer", "collaborator", "approver", "admin"] as const) {
      expect(personActions("owner", person(role), false, true)).toEqual({ disconnect: true, remove: true });
    }
    expect(personActions("owner", person("owner"), true, true)).toEqual({ disconnect: false, remove: false });
  });

  it("lets admins act only on people below admin, never the owner", () => {
    expect(personActions("admin", person("approver"), false, true)).toEqual({ disconnect: true, remove: true });
    expect(personActions("admin", person("admin"), false, true)).toEqual({ disconnect: false, remove: false });
    expect(personActions("admin", person("owner"), false, true)).toEqual({ disconnect: false, remove: false });
  });

  it("gives everyone else nothing", () => {
    for (const role of ["viewer", "commenter", "collaborator", "approver"] as const) {
      expect(personActions(role, person("viewer"), false, true)).toEqual({ disconnect: false, remove: false });
    }
    expect(personActions(null, person("viewer"), false, true)).toEqual({ disconnect: false, remove: false });
  });

  it("offers Disconnect only while they're connected", () => {
    expect(personActions("owner", person("collaborator"), false, false)).toEqual({ disconnect: false, remove: true });
  });
});

describe("canStopSharing", () => {
  const runner = { id: "local" } as RunnerSummary;
  it("is for the owner on the Mac that shares the project", () => {
    const mine: Computer = { name: "This Mac", mine: true, offline: false, runner };
    expect(canStopSharing(mine)).toBe(true);
    expect(canStopSharing({ ...mine, name: "Tobi's Mac", mine: false })).toBe(false);
    expect(canStopSharing(null)).toBe(false);
  });
});

describe("confirmations", () => {
  it("says what removing does, in one line", () => {
    expect(removeConfirm("Ana", "shop-app")).toEqual({ title: "Remove Ana from shop-app?", lines: ["Their running turns stop."], action: "Remove" });
  });

  it("says that stopping disconnects everyone, keeps members and revokes invites", () => {
    const text = stopSharingConfirm("shop-app");
    expect(text.title).toBe("Stop sharing shop-app?");
    expect(text.lines.join(" ")).toBe(
      "Everyone is disconnected now. Running turns on their accounts pause. Members are kept, so sharing again brings them back. Open invites are revoked.",
    );
    expect(text.action).toBe("Stop sharing");
  });
});

describe("hostNoticeLine", () => {
  it("names who did it and the project", () => {
    expect(hostNoticeLine({ kind: "removed", projectName: "shop-app", by: "Tobi" })).toBe("Tobi removed you from shop-app.");
    expect(hostNoticeLine({ kind: "unshared", projectName: "shop-app", by: "Tobi" })).toBe("Tobi stopped sharing shop-app.");
    expect(hostNoticeLine({ kind: "disconnected", by: "Sam" })).toBe("Sam disconnected you.");
  });

  it("stays plain when the host leaves a name out", () => {
    expect(hostNoticeLine({ kind: "removed", projectName: "shop-app" })).toBe("You were removed from shop-app.");
    expect(hostNoticeLine({ kind: "removed" })).toBe("You were removed.");
    expect(hostNoticeLine({ kind: "unshared", projectName: "shop-app" })).toBe("shop-app isn't shared any more.");
    expect(hostNoticeLine({ kind: "unshared" })).toBe("The host stopped sharing.");
    expect(hostNoticeLine({ kind: "disconnected" })).toBe("You were disconnected.");
  });
});

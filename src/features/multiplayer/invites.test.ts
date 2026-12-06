import { describe, expect, it } from "vitest";
import type { InvitePreview } from "@/lib/protocol";
import { firstShareNote, inviteProblemLine, invitedLine, isInviteLink, whenLabel, youCanLines } from "./invites";

describe("join sheet lines", () => {
  const preview: InvitePreview = { byCode: false, inviter: "Tobi", role: "collaborator", hostName: "Tobi's Mac", projectName: "shop-app" };

  it("says who invited you, as what", () => {
    expect(invitedLine(preview)).toBe("Tobi invited you as a Collaborator.");
    expect(invitedLine({ ...preview, role: "approver" })).toBe("Tobi invited you as an Approver.");
    expect(invitedLine({ byCode: true })).toBeNull();
  });

  it("says what the role lets you do, and where commands run", () => {
    expect(youCanLines("viewer", "Tobi's Mac")).toEqual(["see threads, diffs and files."]);
    expect(youCanLines("collaborator", "Tobi's Mac")).toEqual([
      "see threads, diffs and files, and message agents.",
      "Your turns use your own keys. Commands run on Tobi's Mac, not on your computer.",
    ]);
  });

  it("says plainly when an invite can't be used", () => {
    expect(inviteProblemLine("expired", "Tobi")).toBe("This invite has expired. Ask Tobi for a new one.");
    expect(inviteProblemLine("invalid", "Tobi")).toBe("This invite isn't valid.");
  });

  it("tells links from codes", () => {
    expect(isInviteLink(" muon://join#c1.abc")).toBe(true);
    expect(isInviteLink("7KQ4-XM2P-9DRT-Q3VB")).toBe(false);
  });
});

describe("share dialog", () => {
  it("says whose keys pay in the first-share note", () => {
    expect(firstShareNote("shop-app", "members")[2]).toBe("Their turns use their own keys.");
    expect(firstShareNote("shop-app", "host")[2]).toBe("Your keys pay for their turns.");
  });
});

describe("whenLabel", () => {
  it("says today or tomorrow", () => {
    const now = new Date(2026, 11, 5, 9, 0).getTime();
    expect(whenLabel(new Date(2026, 11, 5, 14, 2).getTime(), now)).toMatch(/^today at /);
    expect(whenLabel(new Date(2026, 11, 6, 14, 2).getTime(), now)).toMatch(/^tomorrow at /);
  });
});

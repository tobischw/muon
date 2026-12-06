import { describe, expect, it } from "vitest";
import { sharedNoticeText } from "./notices";

const names: Record<string, string> = { m_ana: "Ana", m_sam: "Sam", m_you: "You" };
const nameOf = (id: string | undefined) => (id && names[id]) || "Someone";
const time = () => "9:00";

describe("sharedNoticeText", () => {
  it("says who took over, whose budget ran out and whose run was missed", () => {
    expect(sharedNoticeText({ kind: "turnTakenOver", turn: 2, from: "m_ana", to: "m_sam", key: "1", at: 0 }, nameOf, time)).toBe("Sam took over this turn.");
    expect(sharedNoticeText({ kind: "waitingForBudget", member: "m_ana", key: "1", at: 0 }, nameOf, time)).toBe("Waiting: Ana's daily budget is used up");
    expect(sharedNoticeText({ kind: "scheduleRunMissed", due: 0, key: "1", at: 0 }, nameOf, time, "m_ana")).toBe("Missed the 9:00 run. Ana was offline.");
    expect(sharedNoticeText({ kind: "turnPaused", turn: 1, reason: "loopGone", loop: "m_ana", key: "1", at: 0 }, nameOf, time)).toBe(
      "Paused · Ana's Muon went offline at 9:00",
    );
  });
});

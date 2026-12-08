import { describe, expect, it } from "vitest";
import type { ThreadMarkContribution } from "@/lib/protocol";
import { keepThreads, markKey, marksFor, setMark } from "./thread-marks";

const pr: ThreadMarkContribution = { extensionId: "muon.pr-helper", id: "prOpen", icon: "lucide:git-pull-request", tooltip: "Pull request open" };
const ci: ThreadMarkContribution = { extensionId: "acme.ci", id: "failing", icon: "lucide:octagon-x", tooltip: "Checks failing" };

describe("thread marks", () => {
  it("turns marks on and off per thread", () => {
    let marks = setMark({}, "t1", markKey(pr.extensionId, pr.id), true);
    marks = setMark(marks, "t1", markKey(ci.extensionId, ci.id), true);
    expect(marks).toEqual({ t1: ["muon.pr-helper/prOpen", "acme.ci/failing"] });
    expect(setMark(marks, "t1", "muon.pr-helper/prOpen", true)).toBe(marks);
    marks = setMark(marks, "t1", "muon.pr-helper/prOpen", false);
    marks = setMark(marks, "t1", "acme.ci/failing", false);
    expect(marks).toEqual({});
  });

  it("draws only marks an active extension still declares, in their declared order", () => {
    const marks = { t1: ["acme.ci/failing", "muon.pr-helper/prOpen", "gone.ext/old"] };
    expect(marksFor(marks, "t1", [pr, ci])).toEqual([pr, ci]);
    expect(marksFor(marks, "t1", [ci])).toEqual([ci]);
    expect(marksFor(marks, "t2", [pr, ci])).toEqual([]);
  });

  it("forgets threads that are gone", () => {
    const marks = { t1: ["a/b"], t2: ["a/b"] };
    expect(keepThreads(marks, (id) => id === "t1")).toEqual({ t1: ["a/b"] });
    expect(keepThreads(marks, () => true)).toBe(marks);
  });
});

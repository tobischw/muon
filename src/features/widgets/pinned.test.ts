import { describe, expect, it } from "vitest";
import type { WidgetItem } from "./item";
import { closeOn, isClosed, newlyWaiting, pinnedSummary, pinnedVersions, waitingIds } from "./pinned";

const pin = (id: string, title: string | null, fields: { version?: number; waiting?: boolean; submitted?: WidgetItem["submitted"] } = {}): WidgetItem => ({
  kind: "widget",
  widget: { id, title, pinned: true, waiting: fields.waiting ?? false, body: [], version: fields.version ?? 1 },
  submitted: fields.submitted ?? null,
  runs: {},
  key: id,
  at: 0,
});

describe("pinnedSummary", () => {
  it("names the widgets by title", () => {
    expect(pinnedSummary([pin("a", "Dev server"), pin("b", "Settings")])).toBe("Dev server · Settings");
  });

  it("calls an untitled widget a widget", () => {
    expect(pinnedSummary([pin("a", null), pin("b", "  ")])).toBe("Widget · Widget");
  });

  it("clips long titles and counts the rest past three", () => {
    const items = [pin("a", "A very long title for a launch bar"), pin("b", "B"), pin("c", "C"), pin("d", "D"), pin("e", "E")];
    expect(pinnedSummary(items)).toBe("A very long title for a… · B · C +2");
  });
});

describe("isClosed", () => {
  const items = [pin("a", "A"), pin("b", "B", { version: 3 })];
  const closedOn = pinnedVersions(items);

  it("is open until the user closes it", () => {
    expect(isClosed(undefined, items)).toBe(false);
    expect(isClosed(closedOn, items)).toBe(true);
  });

  it("stays closed when a widget it was closed on goes away", () => {
    expect(isClosed(closedOn, items.slice(0, 1))).toBe(true);
  });

  it("reopens for a new pin", () => {
    expect(isClosed(closedOn, [...items, pin("c", "C")])).toBe(false);
  });

  it("reopens for a new version of a pinned widget", () => {
    expect(isClosed(closedOn, [items[0], pin("b", "B", { version: 4 })])).toBe(false);
  });

  it("always shows a widget its agent waits on", () => {
    const waiting = [items[0], pin("b", "B", { version: 3, waiting: true })];
    expect(isClosed(closedOn, waiting)).toBe(false);
    const answered = [items[0], pin("b", "B", { version: 3, waiting: true, submitted: { name: "x" } })];
    expect(isClosed(closedOn, answered)).toBe(true);
  });
});

describe("closeOn", () => {
  it("replaces the agent's earlier close and keeps the others", () => {
    const closed = closeOn({ t1: ["a@1"], t2: ["b@1"] }, "t1", ["a@2"]);
    expect(closed).toEqual({ t2: ["b@1"], t1: ["a@2"] });
  });

  it("forgets the oldest agents past its limit", () => {
    let closed: Record<string, string[]> = {};
    for (let i = 0; i < 205; i++) closed = closeOn(closed, `t${i}`, ["a@1"]);
    expect(Object.keys(closed)).toHaveLength(200);
    expect(closed.t0).toBeUndefined();
    expect(closed.t204).toEqual(["a@1"]);
  });
});

describe("newlyWaiting", () => {
  it("opens for a widget that starts waiting", () => {
    const before = waitingIds([pin("a", "A")]);
    const now = waitingIds([pin("a", "A"), pin("b", "B", { waiting: true })]);
    expect(newlyWaiting(before, now)).toBe(true);
  });

  it("doesn't open on the first look, even with a widget waiting", () => {
    expect(newlyWaiting(null, waitingIds([pin("b", "B", { waiting: true })]))).toBe(false);
  });

  it("doesn't open again for a new version of a widget already waiting", () => {
    const before = waitingIds([pin("b", "B", { waiting: true })]);
    const now = waitingIds([pin("b", "B", { waiting: true, version: 2 })]);
    expect(newlyWaiting(before, now)).toBe(false);
  });

  it("doesn't open for pins that don't wait, or once answered", () => {
    expect(newlyWaiting([], waitingIds([pin("a", "A")]))).toBe(false);
    expect(newlyWaiting(["b"], waitingIds([pin("b", "B", { waiting: true, submitted: {} })]))).toBe(false);
  });
});

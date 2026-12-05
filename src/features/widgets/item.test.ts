import { describe, expect, it } from "vitest";
import type { TranscriptItem } from "@/store/agents";
import { canDismiss, isPinnedWidget, type WidgetItem } from "./item";

const widget = (pinned: boolean, waiting = false, submitted: WidgetItem["submitted"] = null): WidgetItem => ({
  kind: "widget",
  widget: { id: "w", title: null, pinned, waiting, body: [], version: 1 },
  submitted,
  runs: {},
  key: "1",
  at: 0,
});

describe("isPinnedWidget", () => {
  it("picks pinned widgets only", () => {
    expect(isPinnedWidget(widget(true))).toBe(true);
    expect(isPinnedWidget(widget(false))).toBe(false);
    const notice: TranscriptItem = { kind: "notice", message: "hi", key: "2", at: 0 };
    expect(isPinnedWidget(notice)).toBe(false);
  });
});

describe("canDismiss", () => {
  it("offers pinned widgets that nobody waits on", () => {
    expect(canDismiss(widget(true))).toBe(true);
    expect(canDismiss(widget(false))).toBe(false);
  });

  it("keeps a widget its agent waits on until it is submitted", () => {
    expect(canDismiss(widget(true, true))).toBe(false);
    expect(canDismiss(widget(true, true, { count: 1 }))).toBe(true);
  });
});

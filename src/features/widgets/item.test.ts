import { describe, expect, it } from "vitest";
import type { TranscriptItem } from "@/store/agents";
import { isPinnedWidget } from "./item";

const widget = (pinned: boolean): TranscriptItem => ({
  kind: "widget",
  widget: { id: "w", title: null, pinned, waiting: false, body: [], version: 1 },
  submitted: null,
  runs: {},
  key: "1",
  at: 0,
});

describe("isPinnedWidget", () => {
  it("picks pinned widgets only", () => {
    expect(isPinnedWidget(widget(true))).toBe(true);
    expect(isPinnedWidget(widget(false))).toBe(false);
    expect(isPinnedWidget({ kind: "notice", message: "hi", key: "2", at: 0 })).toBe(false);
  });
});

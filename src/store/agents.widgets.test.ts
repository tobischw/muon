import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, Widget } from "@/lib/protocol";
import { isPinnedWidget } from "@/features/widgets/item";
import { applyEvents, initialAgentsState } from "./agents";

const info: AgentInfo = {
  id: "t1",
  parentId: null,
  rootId: "t1",
  projectId: "p1",
  kind: "thread",
  title: "t1",
  color: 0,
  options: { model: "claude-opus-5-5", effort: "high", mode: "autoEdit" },
  cwd: "/tmp",
  branch: null,
  forkedFrom: null,
  createdAt: 0,
};

const widget = (id: string, pinned: boolean, version = 1): Widget => ({ id, title: null, pinned, waiting: false, body: [], version });

function transcript(...events: AgentEvent[]) {
  const all: AgentEvent[] = [{ type: "spawned", agent: info }, ...events];
  const envelopes: Envelope[] = all.map((event, i) => ({ seq: i + 1, agentId: "t1", at: i, event }));
  return applyEvents(initialAgentsState, envelopes).agents.t1.transcript;
}

describe("widgetDismissed", () => {
  it("drops the widget from the pinned bar and the transcript", () => {
    const items = transcript(
      { type: "widgetShown", widget: widget("launch", true) },
      { type: "widgetShown", widget: widget("summary", false) },
      { type: "widgetDismissed", widgetId: "launch" },
    );
    expect(items.filter(isPinnedWidget)).toEqual([]);
    expect(items.map((i) => (i.kind === "widget" ? i.widget.id : i.kind))).toEqual(["summary"]);
  });

  it("shows a widget shown again after a dismissal as a new card", () => {
    const items = transcript(
      { type: "widgetShown", widget: widget("launch", true) },
      { type: "widgetDismissed", widgetId: "launch" },
      { type: "notice", message: "later" },
      { type: "widgetShown", widget: widget("launch", true) },
    );
    expect(items.map((i) => i.kind)).toEqual(["notice", "widget"]);
  });

  it("ignores a widget it doesn't know", () => {
    const before = transcript({ type: "widgetShown", widget: widget("launch", true) });
    const after = transcript({ type: "widgetShown", widget: widget("launch", true) }, { type: "widgetDismissed", widgetId: "other" });
    expect(after).toEqual(before);
  });
});

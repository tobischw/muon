import { describe, expect, it } from "vitest";
import { pagePath, presenceReport, presenceView, transcriptFocus, type Looking } from "./presence-report";

const looking = (extra: Partial<Looking> = {}): Looking => ({
  project: "p_shop",
  thread: "t_1",
  panel: null,
  rootOf: (id) => (id === "t_1.sub" ? "t_1" : id),
  spot: null,
  ...extra,
});

describe("presenceView", () => {
  it("is nothing outside a shared project", () => {
    expect(presenceView(looking({ project: null }))).toBeNull();
  });

  it("names the panel in focus, in its thread", () => {
    expect(presenceView(looking({ panel: { kind: "diff", agentId: "t_1.sub", path: "a.ts" } }))).toMatchObject({ kind: "diff", thread: "t_1", path: "a.ts" });
    expect(presenceView(looking({ panel: { kind: "sourceControl" } }))).toMatchObject({ kind: "diff", thread: "t_1" });
    expect(presenceView(looking({ panel: { kind: "file", agentId: "t_1", path: "b.ts" } }))).toMatchObject({ kind: "file", path: "b.ts" });
    expect(presenceView(looking({ panel: { kind: "file", agentId: "t_1", path: "b.ts", view: "changes" } }))?.kind).toBe("diff");
    expect(presenceView(looking({ panel: { kind: "agent", agentId: "t_1.sub" } }))).toMatchObject({ kind: "thread", thread: "t_1" });
  });

  it("gives a page's path only", () => {
    const view = presenceView(looking({ panel: { kind: "browser", url: "http://localhost:3000/cart?token=secret#x" } }));
    expect(view).toMatchObject({ kind: "page", path: "/cart" });
    expect(JSON.stringify(view)).not.toContain("secret");
    expect(pagePath("not a url")).toBeUndefined();
  });

  it("falls back to the thread, then the project", () => {
    expect(presenceView(looking({ panel: { kind: "threads" } }))).toMatchObject({ kind: "thread", thread: "t_1", project: "p_shop" });
    expect(presenceView(looking({ thread: null }))).toEqual({ kind: "project", project: "p_shop", selection: [] });
  });
});

describe("presenceReport", () => {
  it("is idle while the window is unfocused", () => {
    expect(presenceReport(looking({ spot: { agentId: "t_1", itemAt: 5 } }), false, "t_1")).toEqual({ view: null, focus: null, typing: null });
  });

  it("says typing only in the thread in view", () => {
    expect(presenceReport(looking(), true, "t_1").typing).toBe("t_1");
    expect(presenceReport(looking(), true, "t_2").typing).toBeNull();
  });
});

describe("transcriptFocus", () => {
  const thread = presenceView(looking());

  it("says where the thread's transcript, or a subagent's in it, is scrolled to", () => {
    expect(transcriptFocus(thread, { agentId: "t_1", itemAt: 42 }, looking().rootOf)).toEqual({
      kind: "thread",
      project: "p_shop",
      thread: "t_1",
      selection: [],
      itemAt: 42,
    });
    expect(transcriptFocus(thread, { agentId: "t_1.sub", itemAt: 7 }, looking().rootOf)?.thread).toBe("t_1.sub");
  });

  it("says nothing of another thread's transcript, or while a diff is in view", () => {
    expect(transcriptFocus(thread, { agentId: "t_2", itemAt: 42 }, looking().rootOf)).toBeNull();
    const diff = presenceView(looking({ panel: { kind: "sourceControl" } }));
    expect(transcriptFocus(diff, { agentId: "t_1", itemAt: 42 }, looking().rootOf)).toBeNull();
    expect(transcriptFocus(thread, null, looking().rootOf)).toBeNull();
  });
});

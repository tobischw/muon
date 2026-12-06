import { describe, expect, it } from "vitest";
import { pagePath, presenceReport, presenceView, type Looking } from "./presence-report";

const looking = (extra: Partial<Looking> = {}): Looking => ({
  project: "p_shop",
  thread: "t_1",
  panel: null,
  rootOf: (id) => (id === "t_1.sub" ? "t_1" : id),
  ...extra,
});

describe("presenceView", () => {
  it("is nothing outside a shared project", () => {
    expect(presenceView(looking({ project: null }))).toBeNull();
  });

  it("names the panel in focus, in its thread", () => {
    expect(presenceView(looking({ panel: { kind: "diff", agentId: "t_1.sub", path: "a.ts" } }))).toMatchObject({ kind: "diff", thread: "t_1", path: "a.ts" });
    expect(presenceView(looking({ panel: { kind: "changes" } }))).toMatchObject({ kind: "diff", thread: "t_1" });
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
    expect(presenceReport(looking(), false, "t_1")).toEqual({ view: null, typing: null });
  });

  it("says typing only in the thread in view", () => {
    expect(presenceReport(looking(), true, "t_1").typing).toBe("t_1");
    expect(presenceReport(looking(), true, "t_2").typing).toBeNull();
  });
});

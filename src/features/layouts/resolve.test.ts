import { describe, expect, it } from "vitest";
import type { LayoutSpec } from "@/lib/protocol";
import { resolveLayout, shares, type LayoutContext, type ResolvedNode } from "./resolve";

const context = (over: Partial<LayoutContext> = {}): LayoutContext => ({
  focused: "t1",
  others: ["t2"],
  extensionPanels: [],
  serverUrl: null,
  ...over,
});

/** A resolved tree as kinds, e.g. `["agent", "sourceControl"]` for a group; splits as nested arrays. */
function kinds(node: ResolvedNode): unknown {
  return node.kind === "group" ? node.panels.map((p) => p.kind) : { [node.split]: node.children.map(kinds) };
}

describe("resolveLayout", () => {
  it("puts Threads first in the sidebar, and nowhere else", () => {
    const spec: LayoutSpec = { sidebar: ["fileTree", "threads"], main: { split: "row", children: [{ panels: ["thread", "threads"] }, { panels: ["sourceControl"] }] } };
    const layout = resolveLayout(spec, context());
    expect(layout.sidebar.map((p) => p.kind)).toEqual(["threads", "fileTree"]);
    expect(kinds(layout.main)).toEqual({ row: [["agent"], ["sourceControl"]] });
  });

  it("skips kinds the dock doesn't know, then the groups and splits they empty", () => {
    const spec: LayoutSpec = {
      sidebar: [],
      main: { split: "row", children: [{ panels: ["thread"], size: 0.6 }, { split: "column", children: [{ panels: ["holodeck"] }, { panels: ["holodeck", "processes"] }] }] },
    };
    // The column is left with one child, which takes its place.
    expect(kinds(resolveLayout(spec, context()).main)).toEqual({ row: [["agent"], ["processes"]] });
  });

  it("fills thread slots with the focused thread, then the others, then a new thread", () => {
    const spec: LayoutSpec = { sidebar: [], main: { split: "row", children: [{ panels: ["thread"] }, { panels: ["thread"] }, { panels: ["thread"] }] } };
    const layout = resolveLayout(spec, context());
    expect(layout.main).toMatchObject({
      children: [{ panels: [{ kind: "agent", agentId: "t1" }] }, { panels: [{ kind: "agent", agentId: "t2" }] }, { panels: [{ kind: "newThread" }] }],
    });
    expect(layout.focus).toEqual({ kind: "agent", agentId: "t1" });
    // Without a focused thread, the composer is the thread in focus.
    const fresh = resolveLayout({ sidebar: [], main: { panels: ["thread"] } }, context({ focused: null, others: [] }));
    expect(fresh.focus).toEqual({ kind: "newThread" });
  });

  it("still shows the thread when a spec leaves it out", () => {
    const layout = resolveLayout({ sidebar: [], main: { split: "row", children: [{ panels: ["sourceControl"] }, { panels: ["artifacts"] }] } }, context());
    expect(kinds(layout.main)).toEqual({ row: [["agent", "sourceControl"], ["artifacts"]] });
  });

  it("opens a plain browser on the thread's server, and names threads and extension panels", () => {
    const spec: LayoutSpec = {
      sidebar: [{ extension: "acme.board/board" }, { extension: "acme.board/gone" }],
      main: { panels: ["browser", { browser: "https://example.com" }, { thread: "t2" }, { thread: "nope" }] },
    };
    const layout = resolveLayout(
      spec,
      context({
        serverUrl: "http://localhost:5173",
        extensionPanels: [{ extensionId: "acme.board", id: "board", title: "Board", icon: null, entry: "", scope: "thread", placement: null }],
      }),
    );
    expect(layout.sidebar[1]).toEqual({ kind: "extension", extensionId: "acme.board", panelId: "board", title: "Board" });
    expect(layout.sidebar).toHaveLength(2);
    expect(layout.main).toEqual({
      kind: "group",
      panels: [
        { kind: "agent", agentId: "t1" },
        { kind: "browser", url: "http://localhost:5173" },
        { kind: "browser", url: "https://example.com" },
        { kind: "agent", agentId: "t2" },
      ],
    });
  });

  it("shows a panel in one place only", () => {
    const layout = resolveLayout({ sidebar: ["sourceControl"], main: { split: "row", children: [{ panels: ["thread", "sourceControl"] }, { panels: ["sourceControl"] }] } }, context());
    expect(layout.sidebar.map((p) => p.kind)).toEqual(["threads", "sourceControl"]);
    expect(kinds(layout.main)).toEqual(["agent"]);
  });

  it("flattens splits nested too deep, and fits sizes that ask for too much", () => {
    const leaf = (kind: string) => ({ panels: [kind] });
    const spec: LayoutSpec = {
      sidebar: [],
      main: {
        split: "row",
        children: [
          { panels: ["thread"], size: 0.8 },
          { split: "column", size: 0.8, children: [leaf("sourceControl"), { split: "row", children: [leaf("artifacts"), { split: "column", children: [leaf("search"), leaf("project")] }] }] },
        ],
      },
    };
    const layout = resolveLayout(spec, context());
    expect(kinds(layout.main)).toEqual({ row: [["agent"], { column: [["sourceControl"], { row: [["artifacts"], ["search", "project"]] }] }] });
    expect(layout.main.kind === "split" && layout.main.children.map((c) => c.size)).toEqual([0.5, 0.5]);
  });
});

describe("shares", () => {
  it("gives unsized children the rest, and scales fully sized ones to fill", () => {
    expect(shares([{ size: 0.6 }, {}, {}])).toEqual([0.6, 0.2, 0.2]);
    expect(shares([{ size: 0.3 }, { size: 0.3 }])).toEqual([0.5, 0.5]);
    expect(shares([{}, {}])).toEqual([0.5, 0.5]);
  });
});

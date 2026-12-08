import { describe, expect, it } from "vitest";
import type { PanelContribution } from "@/lib/protocol";
import { panelKey, type PanelSpec } from "../panels";
import { barItems, defaultViews, extensionBadges, insertBefore, orderItems, reorder, viewBadges, type DockPanel } from "./views";

const contribution = (id: string, title: string, placement: PanelContribution["placement"]): PanelContribution => ({
  extensionId: "acme.tools",
  id,
  title,
  icon: "lucide:kanban",
  entry: "muon-ext://acme.tools/index.html",
  scope: "thread",
  placement,
});

const keys = (items: { key: string }[]) => items.map((v) => v.key);
const dockPanel = (spec: PanelSpec, inSidebar: boolean, title = "Panel"): DockPanel => ({ key: panelKey(spec), spec, title, inSidebar });

const DEFAULT_KEYS = ["threads", "fileTree:active", "search:active", "changes:active", "git:active", "artifacts:active", "processes:active", "project:active", "skills:active", "people:active"];

describe("defaultViews", () => {
  it("lists Muon's views, then extension panels that ask for the sidebar, by title", () => {
    const views = defaultViews([contribution("z", "Zebra", "sidebar"), contribution("main", "Elsewhere", null), contribution("a", "Alpha", "sidebar")]);
    expect(keys(views)).toEqual([...DEFAULT_KEYS, "extension:acme.tools/a:active", "extension:acme.tools/z:active"]);
    expect(views.at(-1)).toMatchObject({ title: "Zebra", spec: { kind: "extension", panelId: "z", title: "Zebra" } });
  });

  it("adds the Team view only where a team signs in with a company account", () => {
    expect(keys(defaultViews([], true))).toEqual([...DEFAULT_KEYS, "team"]);
    expect(keys(defaultViews([]))).not.toContain("team");
  });

  it("names the shortcuts that exist", () => {
    const shortcuts = Object.fromEntries(defaultViews([]).map((v) => [v.title, v.shortcut]));
    expect(shortcuts).toMatchObject({ Files: "⌘⇧E", Search: "⌘⇧F", Threads: null });
  });
});

describe("barItems", () => {
  const defaults = defaultViews([]);
  const agent: PanelSpec = { kind: "agent", agentId: "t-1" };
  const file: PanelSpec = { kind: "file", agentId: "t-1", path: "src/App.tsx" };

  it("shows every default view while nothing is open", () => {
    expect(keys(barItems(defaults, []))).toEqual(DEFAULT_KEYS);
  });

  it("drops a view dragged out of the sidebar, and brings it back when it's closed or back in", () => {
    const out = [dockPanel({ kind: "search" }, false)];
    expect(keys(barItems(defaults, out))).not.toContain("search:active");
    expect(keys(barItems(defaults, [dockPanel({ kind: "search" }, true)]))).toContain("search:active");
    expect(keys(barItems(defaults, []))).toContain("search:active");
  });

  it("always offers Threads: in the bar unless it's open elsewhere", () => {
    expect(keys(barItems(defaults, [dockPanel({ kind: "threads" }, false)]))).not.toContain("threads");
    expect(keys(barItems(defaults, [dockPanel(agent, false)]))[0]).toBe("threads");
  });

  it("gives any panel in the sidebar an icon, after the default views, in tab order", () => {
    const items = barItems(defaults, [dockPanel(file, true, "App.tsx"), dockPanel(agent, true, "Landing page"), dockPanel({ kind: "newThread" }, false)]);
    expect(keys(items).slice(-2)).toEqual(["file:t-1:src/App.tsx", "agent:t-1"]);
    expect(items.at(-1)).toMatchObject({ spec: agent, title: "Landing page", shortcut: null });
    expect(keys(items)).not.toContain("newThread");
  });

  it("lists a panel once even if it's somehow open twice", () => {
    const items = barItems(defaults, [dockPanel(agent, true), dockPanel(agent, true)]);
    expect(keys(items).filter((k) => k === "agent:t-1")).toHaveLength(1);
  });
});

describe("orderItems", () => {
  const items = defaultViews([contribution("a", "Alpha", "sidebar")]);

  it("keeps the default order until the user reorders", () => {
    expect(orderItems(items, [])).toEqual(items);
  });

  it("follows the saved order, ignoring keys that are gone and repeats", () => {
    const ordered = keys(orderItems(items, ["search:active", "gone", "threads", "search:active"]));
    expect(ordered[0]).toBe("search:active");
    expect(new Set(ordered)).toEqual(new Set(keys(items)));
    expect(ordered).toHaveLength(items.length);
  });

  it("puts an item the order doesn't name after the one it follows by default", () => {
    const withAgent = [...items, { key: "agent:t-1" }];
    const saved = keys(items).filter((k) => k !== "fileTree:active").reverse();
    const ordered = keys(orderItems(withAgent, saved));
    expect(ordered.indexOf("fileTree:active")).toBe(ordered.indexOf("threads") + 1);
    expect(ordered.indexOf("agent:t-1")).toBe(ordered.indexOf("extension:acme.tools/a:active") + 1);
  });
});

describe("reorder", () => {
  const order = ["a", "b", "c", "d"];

  it("puts an item moved up before its target, and one moved down after it", () => {
    expect(reorder(order, "d", "b")).toEqual(["a", "d", "b", "c"]);
    expect(reorder(order, "a", "c")).toEqual(["b", "c", "a", "d"]);
  });

  it("changes nothing for a drop on itself or an unknown key", () => {
    expect(reorder(order, "b", "b")).toEqual(order);
    expect(reorder(order, "x", "b")).toEqual(order);
  });
});

describe("insertBefore", () => {
  it("puts a dropped panel before the icon it landed on, or last", () => {
    expect(insertBefore(["a", "b", "c"], "x", "b")).toEqual(["a", "x", "b", "c"]);
    expect(insertBefore(["a", "b"], "x", null)).toEqual(["a", "b", "x"]);
    expect(insertBefore(["a", "b"], "x", "gone")).toEqual(["a", "b", "x"]);
  });

  it("moves a key the bar already has instead of repeating it", () => {
    expect(insertBefore(["a", "x", "b"], "x", "a")).toEqual(["x", "a", "b"]);
  });
});

describe("extensionBadges", () => {
  it("badges an extension's own sidebar panel, quietly, while it still contributes it", () => {
    const pr = { extensionId: "muon.pr-helper", id: "pr", title: "Pull request", icon: null, entry: "x", scope: "thread", placement: "sidebar" } as PanelContribution;
    const key = panelKey({ kind: "extension", extensionId: "muon.pr-helper", panelId: "pr", title: "Pull request" });
    expect(extensionBadges({ "muon.pr-helper/pr": 3, "gone.ext/panel": 2 }, [pr])).toEqual({ [key]: { count: 3, tone: "idle", label: "3" } });
    expect(extensionBadges({}, [pr])).toEqual({});
  });
});

describe("viewBadges", () => {
  it("counts waiting threads, changed files, running processes and people asking to join, in their status colors", () => {
    expect(viewBadges({ waiting: 2, finished: 1, working: 4, changed: 1, running: 3, joining: 1 })).toEqual({
      threads: { count: 2, tone: "waiting", label: "2 threads need you" },
      "changes:active": { count: 1, tone: "idle", label: "1 changed file" },
      "processes:active": { count: 3, tone: "working", label: "3 processes running" },
      "people:active": { count: 1, tone: "waiting", label: "1 person wants to join" },
    });
  });

  it("has no badge for nothing", () => {
    expect(viewBadges({ waiting: 0, finished: 0, working: 0, changed: 0, running: 0, joining: 0 })).toEqual({});
  });

  it("shows on Threads what matters most: needs you, then just finished, then working", () => {
    const none = { waiting: 0, finished: 0, working: 0, changed: 0, running: 0, joining: 0 };
    expect(viewBadges({ ...none, finished: 2, working: 3 }).threads).toEqual({ count: 2, tone: "done", label: "2 threads just finished" });
    expect(viewBadges({ ...none, working: 1 }).threads).toEqual({ count: 1, tone: "working", label: "1 thread working" });
  });
});

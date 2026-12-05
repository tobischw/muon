import { describe, expect, it } from "vitest";
import type { PanelContribution } from "@/lib/protocol";
import { orderViews, reorder, sidebarViews, viewBadges } from "./views";

const panel = (id: string, title: string, placement: PanelContribution["placement"]): PanelContribution => ({
  extensionId: "acme.tools",
  id,
  title,
  icon: "lucide:kanban",
  entry: "muon-ext://acme.tools/index.html",
  scope: "thread",
  placement,
});

const keys = (views: { key: string }[]) => views.map((v) => v.key);

describe("sidebarViews", () => {
  it("lists Muon's views, then extension panels that ask for the sidebar, by title", () => {
    const views = sidebarViews([panel("z", "Zebra", "sidebar"), panel("main", "Elsewhere", null), panel("a", "Alpha", "sidebar")]);
    expect(keys(views)).toEqual([
      "threads",
      "fileTree:active",
      "search:active",
      "changes:active",
      "artifacts:active",
      "processes:active",
      "project:active",
      "extension:acme.tools/a:active",
      "extension:acme.tools/z:active",
    ]);
    expect(views.at(-1)).toMatchObject({ title: "Zebra", icon: "lucide:kanban", spec: { kind: "extension", panelId: "z", title: "Zebra" } });
  });

  it("names the shortcuts that exist", () => {
    const shortcuts = Object.fromEntries(sidebarViews([]).map((v) => [v.title, v.shortcut]));
    expect(shortcuts).toMatchObject({ Files: "⌘⇧E", Search: "⌘⇧F", Threads: null });
  });
});

describe("orderViews", () => {
  const views = sidebarViews([panel("a", "Alpha", "sidebar")]);

  it("keeps the default order until the user reorders", () => {
    expect(orderViews(views, [])).toEqual(views);
  });

  it("follows the saved order, ignoring views that are gone and repeats", () => {
    const ordered = keys(orderViews(views, ["search:active", "gone", "threads", "search:active"]));
    expect(ordered[0]).toBe("search:active");
    expect(ordered.indexOf("threads")).toBeGreaterThan(0);
    expect(new Set(ordered)).toEqual(new Set(keys(views)));
    expect(ordered).toHaveLength(views.length);
  });

  it("puts a view the order doesn't name after the one it follows by default", () => {
    const saved = keys(views).filter((k) => k !== "fileTree:active" && !k.startsWith("extension:")).reverse();
    const ordered = keys(orderViews(views, saved));
    expect(ordered.indexOf("fileTree:active")).toBe(ordered.indexOf("threads") + 1);
    expect(ordered.indexOf("extension:acme.tools/a:active")).toBe(ordered.indexOf("project:active") + 1);
  });
});

describe("reorder", () => {
  const order = ["a", "b", "c", "d"];

  it("puts a view moved up before its target, and one moved down after it", () => {
    expect(reorder(order, "d", "b")).toEqual(["a", "d", "b", "c"]);
    expect(reorder(order, "a", "c")).toEqual(["b", "c", "a", "d"]);
  });

  it("changes nothing for a drop on itself or an unknown key", () => {
    expect(reorder(order, "b", "b")).toEqual(order);
    expect(reorder(order, "x", "b")).toEqual(order);
  });
});

describe("viewBadges", () => {
  it("counts waiting threads, changed files and running processes, in their status colors", () => {
    expect(viewBadges({ waiting: 2, changed: 1, running: 3 })).toEqual({
      threads: { count: 2, tone: "waiting", label: "2 threads need you" },
      "changes:active": { count: 1, tone: "idle", label: "1 changed file" },
      "processes:active": { count: 3, tone: "working", label: "3 processes running" },
    });
  });

  it("has no badge for nothing", () => {
    expect(viewBadges({ waiting: 0, changed: 0, running: 0 })).toEqual({});
  });
});

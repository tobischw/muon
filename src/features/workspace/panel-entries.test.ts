import { describe, expect, it, vi } from "vitest";
import type { ExtensionList, ExtensionSummary, PanelContribution } from "@/lib/protocol";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));

const { paletteLabel, panelEntries } = await import("./panel-entries");
const { showsExtension, turnedOff } = await import("./close-extension-panels");
const { STANDALONE_KINDS } = await import("./panels");

const panel = (extensionId: string, id: string, title: string, scope: PanelContribution["scope"] = "project"): PanelContribution => ({
  extensionId,
  id,
  title,
  icon: "lucide:kanban",
  entry: `muon-ext://${extensionId}/index.html`,
  scope,
  placement: null,
});

const extension = (id: string, displayName: string, enabledGlobally = true) =>
  ({ id, displayName, enabledGlobally, status: enabledGlobally ? "active" : "disabled" }) as ExtensionSummary;

const list = (...extensions: ExtensionSummary[]): ExtensionList => ({ generation: 1, safeMode: false, extensions, recommended: [] });

describe("panelEntries", () => {
  it("lists Muon's standalone panels, then the contributed ones by title", () => {
    const entries = panelEntries([panel("acme.board", "board", "Tickets"), panel("acme.notes", "notes", "Notes", "global")], [extension("acme.board", "Board")]);
    expect(entries.map((e) => e.key)).toEqual([...STANDALONE_KINDS, "extension:acme.notes/notes", "extension:acme.board/board"]);
    const tickets = entries.find((e) => e.title === "Tickets")!;
    expect(tickets.spec).toEqual({ kind: "extension", extensionId: "acme.board", panelId: "board", title: "Tickets" });
    expect(tickets.icon).toBe("lucide:kanban");
    expect(tickets.needsProject).toBe(true);
    expect(entries.find((e) => e.title === "Notes")!.needsProject).toBe(false);
  });

  it("names the extension only when titles collide", () => {
    const entries = panelEntries(
      [panel("acme.board", "board", "Tickets"), panel("other.jira", "board", "tickets"), panel("acme.search", "s", "Search")],
      [extension("acme.board", "Board")],
    );
    const detail = (key: string) => entries.find((e) => e.key === key)!.detail;
    expect(detail("extension:acme.board/board")).toBe("Board");
    expect(detail("extension:other.jira/board")).toBe("other.jira");
    // Beside Muon's own Search, which needs no name.
    expect(detail("extension:acme.search/s")).toBe("acme.search");
    expect(detail("search")).toBe(null);
  });

  it("offers the browser and the terminal in ⌘K as new ones", () => {
    const entries = panelEntries([], []);
    expect(paletteLabel(entries.find((e) => e.key === "browser")!)).toBe("New browser tab");
    expect(paletteLabel(entries.find((e) => e.key === "terminal")!)).toBe("New terminal");
    expect(paletteLabel(entries.find((e) => e.key === "fileTree")!)).toBe("Show Files");
  });

  it("is just Muon's panels before extensions load", () => {
    expect(panelEntries([], []).map((e) => e.key)).toEqual([...STANDALONE_KINDS]);
  });
});

describe("turnedOff", () => {
  it("finds extensions uninstalled or disabled globally", () => {
    const before = list(extension("acme.board", "Board"), extension("acme.notes", "Notes"), extension("acme.off", "Off", false));
    expect(turnedOff(before, list(extension("acme.notes", "Notes", false), extension("acme.off", "Off", false)))).toEqual(new Set(["acme.board", "acme.notes"]));
    expect(turnedOff(before, before)).toEqual(new Set());
  });

  it("closes nothing before both lists are known", () => {
    expect(turnedOff(null, list())).toEqual(new Set());
    expect(turnedOff(list(extension("acme.board", "Board")), null)).toEqual(new Set());
  });

  it("matches only that extension's panels", () => {
    const off = new Set(["acme.board"]);
    expect(showsExtension({ kind: "extension", extensionId: "acme.board", panelId: "board", preview: false }, off)).toBe(true);
    expect(showsExtension({ kind: "extension", extensionId: "acme.notes", panelId: "notes", preview: false }, off)).toBe(false);
    expect(showsExtension({ kind: "threads", preview: false }, off)).toBe(false);
  });
});

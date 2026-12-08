import { beforeEach, describe, expect, it, vi } from "vitest";

/** A localStorage that only this test reads, so what's saved can be checked. */
const storage = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (key: string) => storage.get(key) ?? null,
  setItem: (key: string, value: string) => storage.set(key, value),
  removeItem: (key: string) => storage.delete(key),
});

const { placeKey, rememberedPlace, rememberPlace, resetPanelPlaces, usePanelPlaces, withPlace } = await import("./panel-places");

beforeEach(() => {
  resetPanelPlaces();
  storage.clear();
});

describe("placeKey", () => {
  it("is the kind, or the extension panel", () => {
    expect(placeKey({ kind: "terminal", processId: "p" })).toBe("terminal");
    expect(placeKey({ kind: "extension", extensionId: "acme.board", panelId: "board", threadId: "t" })).toBe("extension:acme.board/board");
  });
});

describe("withPlace", () => {
  it("keeps a place away from home and forgets one back at home", () => {
    const places = withPlace({}, "terminal", "center", "bottom");
    expect(places).toEqual({ terminal: "center" });
    expect(withPlace(places, "terminal", "bottom", "bottom")).toEqual({});
    expect(withPlace(places, "changes", "sidebar", "sidebar")).toEqual({ terminal: "center" });
  });
});

describe("remembering and resetting", () => {
  it("remembers a drag away from home, for every tab and the next launch", () => {
    rememberPlace({ kind: "terminal" }, "center", "bottom");
    expect(rememberedPlace({ kind: "terminal", processId: "q" })).toBe("center");
    expect(JSON.parse(storage.get("muon.panelPlaces")!)).toEqual({ terminal: "center" });
  });

  it("forgets everything on reset, in storage too", () => {
    rememberPlace({ kind: "terminal" }, "center", "bottom");
    rememberPlace({ kind: "sourceControl" }, "bottom", "sidebar");
    resetPanelPlaces();
    expect(usePanelPlaces.getState().places).toEqual({});
    expect(rememberedPlace({ kind: "terminal" })).toBeUndefined();
    expect(storage.has("muon.panelPlaces")).toBe(false);
  });
});

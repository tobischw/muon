// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { inMainWindow, isMainWindow, mainWindowStorage, parseWindowMode, windowLabel, type WindowMode } from "./window-mode";

const POPOUT: WindowMode = { kind: "popout", id: "0b5c9d1e-7a2f" };
const MAIN: WindowMode = { kind: "main" };

describe("parseWindowMode", () => {
  it("is the main window without a pop-out id", () => {
    expect(parseWindowMode("")).toEqual(MAIN);
    expect(parseWindowMode("?other=1")).toEqual(MAIN);
  });

  it("reads a pop-out's id", () => {
    expect(parseWindowMode("?window=0b5c9d1e-7a2f")).toEqual(POPOUT);
    expect(parseWindowMode("?x=1&window=abc")).toEqual({ kind: "popout", id: "abc" });
  });

  it("takes only ids that can be window labels, as the shell does", () => {
    for (const search of ["?window=", "?window=../main", "?window=a%20b", "?window=x:y", `?window=${"a".repeat(65)}`]) {
      expect(parseWindowMode(search)).toEqual(MAIN);
    }
  });
});

describe("window labels", () => {
  it("are the shell's: main, or popout-<id>", () => {
    expect(windowLabel(MAIN)).toBe("main");
    expect(windowLabel(POPOUT)).toBe("popout-0b5c9d1e-7a2f");
  });

  it("make the tests' page the main window", () => {
    expect(isMainWindow()).toBe(true);
    expect(isMainWindow(POPOUT)).toBe(false);
  });
});

describe("inMainWindow", () => {
  it("starts once-per-app work in the main window and hands back its stop function", () => {
    const stop = vi.fn();
    const start = vi.fn(() => stop);
    expect(inMainWindow(start, MAIN)).toBe(stop);
    expect(start).toHaveBeenCalledOnce();
  });

  it("starts nothing in a pop-out, whose stop function does nothing", () => {
    const start = vi.fn(() => Promise.resolve(() => {}));
    const stop = inMainWindow(start, POPOUT);
    expect(start).not.toHaveBeenCalled();
    expect(typeof stop).toBe("function");
    expect(() => (stop as () => void)()).not.toThrow();
  });
});

describe("mainWindowStorage", () => {
  beforeEach(() => localStorage.clear());

  it("is localStorage in the main window", () => {
    mainWindowStorage(MAIN).setItem("muon.tabs", "main's");
    expect(localStorage.getItem("muon.tabs")).toBe("main's");
  });

  it("lets a pop-out read what the main window saved, never write over it", () => {
    localStorage.setItem("muon.tabs", "main's");
    const storage = mainWindowStorage(POPOUT);
    expect(storage.getItem("muon.tabs")).toBe("main's");
    void storage.setItem("muon.tabs", "pop-out's");
    void storage.removeItem("muon.tabs");
    expect(localStorage.getItem("muon.tabs")).toBe("main's");
  });
});

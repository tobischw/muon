import { describe, expect, it } from "vitest";
import { escapeLeavesFocus, exitFocusMode, toggleFocusMode, type FocusablePanel } from "./focus-mode";

/** A dock of two groups, one of which can fill it, and a panel in each. */
function fakeDock() {
  let maximized: string | null = null;
  let active: string | null = null;
  const panel = (id: string, group: string): FocusablePanel => ({
    isMaximized: () => maximized === group,
    maximize: () => (maximized = group),
    exitMaximized: () => maximized === group && (maximized = null),
    setActive: () => (active = id),
  });
  const api = { hasMaximizedGroup: () => maximized !== null, exitMaximizedGroup: () => (maximized = null) };
  return { api, maximized: () => maximized, active: () => active, thread: panel("thread", "main"), shell: panel("shell", "bottom") };
}

describe("toggleFocusMode", () => {
  it("fills the dock with the panel's group, in front, and the second toggle puts the layout back", () => {
    const dock = fakeDock();
    toggleFocusMode(dock.shell);
    expect(dock.maximized()).toBe("bottom");
    expect(dock.active()).toBe("shell");
    toggleFocusMode(dock.shell);
    expect(dock.maximized()).toBeNull();
  });

  it("moves focus mode to another panel's group from there", () => {
    const dock = fakeDock();
    toggleFocusMode(dock.shell);
    toggleFocusMode(dock.thread);
    expect(dock.maximized()).toBe("main");
  });
});

describe("exitFocusMode", () => {
  it("puts the layout back, and says whether there was anything to put back", () => {
    const dock = fakeDock();
    expect(exitFocusMode(dock.api)).toBe(false);
    toggleFocusMode(dock.thread);
    expect(exitFocusMode(dock.api)).toBe(true);
    expect(dock.maximized()).toBeNull();
  });
});

describe("escapeLeavesFocus", () => {
  const esc = (target: object | null, defaultPrevented = false) => ({ key: "Escape", defaultPrevented, target: target as EventTarget | null });

  it("takes an Esc nothing else handled", () => {
    expect(escapeLeavesFocus(esc(null))).toBe(true);
    expect(escapeLeavesFocus(esc({ tagName: "BUTTON" }))).toBe(true);
    expect(escapeLeavesFocus({ ...esc(null), key: "Enter" })).toBe(false);
  });

  it("leaves Esc to menus and dialogs that took it, and to fields, editors and terminals", () => {
    expect(escapeLeavesFocus(esc(null, true))).toBe(false);
    for (const tagName of ["INPUT", "TEXTAREA", "SELECT"]) expect(escapeLeavesFocus(esc({ tagName }))).toBe(false);
    expect(escapeLeavesFocus(esc({ tagName: "DIV", isContentEditable: true }))).toBe(false);
  });
});

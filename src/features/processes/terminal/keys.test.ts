import { describe, expect, it } from "vitest";
import { isNewTerminalKey, terminalKey } from "./keys";

const key = (k: string, metaKey = false) => ({ key: k, metaKey });

describe("terminalKey", () => {
  it("sends plain and Ctrl keys to the program", () => {
    expect(terminalKey(key("c"), false)).toBe("terminal");
    expect(terminalKey(key("ArrowUp"), false)).toBe("terminal");
    expect(terminalKey(key("Tab"), true)).toBe("terminal");
  });

  it("copies with ⌘C only when something is selected", () => {
    expect(terminalKey(key("c", true), true)).toBe("copy");
    expect(terminalKey(key("C", true), true)).toBe("copy");
    expect(terminalKey(key("c", true), false)).toBe("app");
  });

  it("pastes and selects in the terminal", () => {
    expect(terminalKey(key("v", true), false)).toBe("paste");
    expect(terminalKey(key("a", true), false)).toBe("selectAll");
  });

  it("leaves the app's ⌘ shortcuts to the app", () => {
    for (const k of ["k", "w", "b", "t", "1", "f", ","]) expect(terminalKey(key(k, true), false)).toBe("app");
  });
});

describe("isNewTerminalKey", () => {
  const shortcut = (code: string, mods: { ctrlKey?: boolean; metaKey?: boolean; altKey?: boolean; shiftKey?: boolean } = {}) => ({
    code,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    ...mods,
  });

  it("is ⌃` and nothing else", () => {
    expect(isNewTerminalKey(shortcut("Backquote", { ctrlKey: true }))).toBe(true);
    expect(isNewTerminalKey(shortcut("Backquote"))).toBe(false);
    expect(isNewTerminalKey(shortcut("Backquote", { metaKey: true }))).toBe(false);
    expect(isNewTerminalKey(shortcut("Backquote", { ctrlKey: true, shiftKey: true }))).toBe(false);
    expect(isNewTerminalKey(shortcut("KeyK", { ctrlKey: true }))).toBe(false);
  });
});

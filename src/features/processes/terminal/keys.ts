// Which keys a focused, interactive terminal keeps and which belong to the app. Pure.

type Key = Pick<KeyboardEvent, "key" | "metaKey">;

/** What a key does in a focused terminal. */
export type TerminalKey =
  /** Sent to the program as a terminal would send it. */
  | "terminal"
  /** Copies the selection. */
  | "copy"
  | "selectAll"
  /** Left to the browser, whose paste event the terminal takes (bracketed when the program asks). */
  | "paste"
  /** Left to the app: the palette, tabs, the sidebar and other ⌘ shortcuts. */
  | "app";

/**
 * ⌘ keys are the app's, as everywhere on macOS, except copy, paste and select all, which act on the
 * terminal. Everything else goes to the program, Ctrl keys included (^C, ^D, ^R, ^L, ^W…).
 */
export function terminalKey(e: Key, hasSelection: boolean): TerminalKey {
  if (!e.metaKey) return "terminal";
  switch (e.key.toLowerCase()) {
    case "c":
      return hasSelection ? "copy" : "app";
    case "v":
      return "paste";
    case "a":
      return "selectAll";
    default:
      return "app";
  }
}

/** Whether a key event comes from inside an interactive terminal (Terminal.tsx marks it `data-terminal`). */
export function inTerminal(target: EventTarget | null): boolean {
  return typeof Element !== "undefined" && target instanceof Element && target.closest("[data-terminal]") !== null;
}

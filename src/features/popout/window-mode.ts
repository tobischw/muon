// Which window this page is: the main window, or a pop-out showing one panel in a native window
// of its own (`index.html?window=<id>`, src-tauri/src/popout.rs). Each window runs the app with
// its own stores, following the engine like the main window does, so it stays live. They share
// the app's storage, though, and work done once per app (notifications, the Dock, updates,
// presence, opened links and folders) stays with the main window.
import type { StateStorage } from "zustand/middleware";

export type WindowMode = { kind: "main" } | { kind: "popout"; id: string };

/** The main window's label (tauri.conf.json). Its app webview has the same label. */
export const MAIN_WINDOW_LABEL = "main";
/** Must match LABEL_PREFIX in src-tauri/src/popout.rs, which checks ids the same way. */
const POPOUT_LABEL_PREFIX = "popout-";
const POPOUT_ID = /^[A-Za-z0-9-]{1,64}$/;

const MAIN: WindowMode = { kind: "main" };
const NOOP = () => {};

/** The window a page's query string names; anything that isn't a pop-out id is the main window. */
export function parseWindowMode(search: string): WindowMode {
  const id = new URLSearchParams(search).get("window");
  return id && POPOUT_ID.test(id) ? { kind: "popout", id } : MAIN;
}

/** This page's window. It never changes while the page is loaded. */
export const WINDOW_MODE: WindowMode = typeof window === "undefined" ? MAIN : parseWindowMode(window.location.search);

export function isMainWindow(mode: WindowMode = WINDOW_MODE): boolean {
  return mode.kind === "main";
}

export function popoutLabel(id: string): string {
  return `${POPOUT_LABEL_PREFIX}${id}`;
}

/** This window's label, which is also its app webview's: where events meant for it are sent. */
export function windowLabel(mode: WindowMode = WINDOW_MODE): string {
  return mode.kind === "main" ? MAIN_WINDOW_LABEL : popoutLabel(mode.id);
}

/**
 * Starts once-per-app work only in the main window; a pop-out gets a stop function that does
 * nothing. `start` may return a promise of one, as the engine followers do.
 */
export function inMainWindow<T>(start: () => T, mode: WindowMode = WINDOW_MODE): T | (() => void) {
  return isMainWindow(mode) ? start() : NOOP;
}

/**
 * Storage for state the main window owns, such as its top-level tabs. Pop-outs read it but never
 * write it, so their single-panel state can't overwrite the main window's.
 */
export function mainWindowStorage(mode: WindowMode = WINDOW_MODE): StateStorage {
  if (isMainWindow(mode)) return localStorage;
  return { getItem: (name) => localStorage.getItem(name), setItem: NOOP, removeItem: NOOP };
}

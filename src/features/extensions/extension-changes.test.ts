// What the UI does when the installed extensions change: everything that lists contributions
// (the store, ⌘K, the theme picker, settings) follows the engine's `extensionsChanged`, and an
// install's toast sees the extension's themes however the event and the response interleave.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { EngineEvent, ExtensionList, Preferences, ThemeContribution, UiContributions } from "@/lib/protocol";

/** What the engine has installed; changed by the tests, read by every fetch. */
const engine = { themes: [] as ThemeContribution[], colorOptions: [] as string[] };
/** Fetches of the contributions wait here until the test lets them through, when it holds them. */
const held: (() => void)[] = [];
let holding = false;
let onEngine: ((event: { payload: EngineEvent }) => void) | null = null;

function contributions(): UiContributions {
  return {
    generation: engine.themes.length,
    themes: [...engine.themes],
    editorThemes: [],
    commands: [],
    composerActions: [],
    taskListActions: [],
    statusItems: [],
    previews: [],
    panels: [],
    mains: [],
    presetSuggestions: [],
    layoutProfiles: [],
    layoutSuggestions: [],
    sharingPresets: [],
    menus: [],
    threadMarks: [],
    granted: {},
  };
}

function preferences(): Preferences {
  const spec = {
    key: "appearance.colorTheme",
    category: "Appearance",
    title: "Color theme",
    description: "",
    kind: { type: "enum", open: true, options: engine.colorOptions.map((value) => ({ value, label: value, description: "" })) },
    default: "muon.themes/muon",
    appliesTo: "ui",
    extensionId: null,
  };
  return { path: "", text: "{}", values: { "appearance.colorTheme": "muon.themes/muon" }, specs: [spec], problems: [] } as unknown as Preferences;
}

const list = (): ExtensionList => ({ generation: engine.themes.length, safeMode: false, extensions: [], recommended: [] });

const invoke = vi.fn(async (command: string): Promise<unknown> => {
  switch (command) {
    case "extensions":
      return list();
    case "extension_contributions": {
      const reply = contributions();
      if (holding) await new Promise<void>((resolve) => held.push(resolve));
      return reply;
    }
    case "extensions_marketplaces":
      return [];
    case "preferences":
      return preferences();
    case "extension_plan_install":
      return { planId: "plan-1", id: "acme.paper", displayName: "Paper", size: 1, replaces: null, newPermissions: [], capabilities: [] };
    case "extension_install":
      install();
      return { id: "acme.paper", displayName: "Paper" };
    default:
      throw new Error(`unexpected command ${command}`);
  }
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: (command: string) => invoke(command) }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (_channel: string, handler: (event: { payload: EngineEvent }) => void) => {
    onEngine = handler;
    return () => {};
  }),
}));
const success = vi.fn();
vi.mock("sonner", () => ({ toast: Object.assign(vi.fn(), { success, error: vi.fn() }) }));

const { followExtensions, refreshExtensions, useExtensions } = await import("./store");
const { installExtension, useConsent } = await import("./install");
const { usePreferences } = await import("@/features/preferences/store");
const { colorThemeRows } = await import("@/features/themes/picker");

const PAPER: ThemeContribution = { id: "acme.paper/paper", extensionId: "acme.paper", title: "Paper", light: { colors: {} }, dark: null } as unknown as ThemeContribution;

/** The engine installs Paper (the event goes out separately, as from the delivery thread). */
function install() {
  engine.themes = [PAPER];
  engine.colorOptions = [PAPER.id];
}

function emit(event: EngineEvent) {
  onEngine?.({ payload: event });
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
const themeIds = () => useExtensions.getState().contributions?.themes.map((t) => t.id) ?? [];
const colorOptions = () => {
  const kind = usePreferences.getState().prefs?.specs.find((s) => s.key === "appearance.colorTheme")?.kind;
  return kind?.type === "enum" ? kind.options.map((o) => o.value) : [];
};

let stop: () => void = () => {};

beforeEach(async () => {
  engine.themes = [];
  engine.colorOptions = [];
  holding = false;
  held.length = 0;
  success.mockClear();
  stop = await followExtensions();
  await usePreferences.getState().reload();
  await settle();
});

afterEach(() => {
  stop();
  vi.useRealTimers();
});

describe("when extensions change", () => {
  it("refetches the contributions, so ⌘K and the theme picker list the new theme", async () => {
    expect(themeIds()).toEqual([]);
    install();
    emit({ type: "extensionsChanged", generation: 2 });
    await vi.waitFor(() => expect(themeIds()).toEqual([PAPER.id]));

    const saved = { colorTheme: "muon.themes/muon", editorTheme: "auto", appearance: "light" as const };
    const rows = colorThemeRows(useExtensions.getState().contributions!.themes, saved, false);
    expect(rows.map((r) => r.label)).toEqual(["Paper"]);
  });

  it("reloads settings, so the theme settings offer the new theme", async () => {
    vi.useFakeTimers();
    install();
    emit({ type: "extensionsChanged", generation: 2 });
    // A burst of changes (a dev folder saving several files) loads settings once.
    emit({ type: "extensionsChanged", generation: 3 });
    await vi.runAllTimersAsync();
    vi.useRealTimers();
    await vi.waitFor(() => expect(colorOptions()).toEqual([PAPER.id]));
    expect(invoke.mock.calls.filter(([command]) => command === "preferences")).toHaveLength(2);
  });
});

describe("installing a theme", () => {
  it("offers to use it even when the engine's event arrives after the install's response", async () => {
    holding = true;
    const done = installExtension({ kind: "marketplace", id: "acme.paper", source: null, version: null });
    await vi.waitFor(() => expect(useConsent.getState().queue).toHaveLength(1));
    useConsent.getState().queue[0].answer(true);
    // The install's own refresh is under way; then the event starts a newer one.
    await vi.waitFor(() => expect(held).toHaveLength(1));
    emit({ type: "extensionsChanged", generation: 2 });
    await vi.waitFor(() => expect(held).toHaveLength(2));
    held.shift()!();
    await settle();
    held.shift()!();
    await done;
    const [, options] = success.mock.calls[0];
    expect(options.action.label).toBe("Use theme");
  });

  it("waits for the newest refresh before resolving", async () => {
    holding = true;
    install();
    const first = refreshExtensions();
    const second = refreshExtensions();
    await vi.waitFor(() => expect(held).toHaveLength(2));
    held.shift()!();
    let firstDone = false;
    void first.then(() => (firstDone = true));
    await settle();
    expect(firstDone).toBe(false);
    held.shift()!();
    await Promise.all([first, second]);
    expect(themeIds()).toEqual([PAPER.id]);
  });
});

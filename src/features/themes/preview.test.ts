import { beforeEach, describe, expect, it, vi } from "vitest";

const settings: Record<string, string> = {};
const set = vi.fn((key: string, value: string) => {
  settings[key] = value;
  return Promise.resolve();
});
const specs = ["appearance.colorTheme", "editor.theme", "appearance.theme"].map((key) => ({ key }));

vi.mock("@/features/preferences/store", () => ({
  UI_SETTINGS: { theme: "appearance.theme" },
  settingValue: (key: string, fallback: string) => settings[key] ?? fallback,
  usePreferences: { getState: () => ({ prefs: { specs }, set }) },
  useSetting: () => {
    throw new Error("not used here");
  },
}));

const { appearanceFor, changesToKeep, keepTheme, previewTheme, savedSelection, useThemePreview } = await import("./preview");

beforeEach(() => {
  for (const key of Object.keys(settings)) delete settings[key];
  set.mockClear();
  previewTheme(null);
});

describe("previewing", () => {
  it("shows a theme without saving it, and drops it to bring the saved look back", () => {
    previewTheme({ editorTheme: "acme.harbor/night" });
    expect(useThemePreview.getState().preview).toEqual({ editorTheme: "acme.harbor/night" });
    expect(savedSelection().editorTheme).toBe("auto");

    previewTheme(null);
    expect(useThemePreview.getState().preview).toBeNull();
    expect(set).not.toHaveBeenCalled();
  });

  it("keeps a theme by saving only what changed, and ends the preview", () => {
    settings["appearance.theme"] = "dark";
    previewTheme({ colorTheme: "acme.paper/paper", appearance: "dark" });
    keepTheme({ colorTheme: "acme.paper/paper", appearance: "dark" });
    expect(set.mock.calls).toEqual([["appearance.colorTheme", "acme.paper/paper"]]);
    expect(useThemePreview.getState().preview).toBeNull();
  });
});

describe("changesToKeep", () => {
  const saved = { colorTheme: "muon.themes/muon", editorTheme: "auto", appearance: "system" } as const;

  it("lists settings that differ from what's saved", () => {
    expect(changesToKeep(saved, { editorTheme: "acme.harbor/night", appearance: "system" })).toEqual([["editor.theme", "acme.harbor/night"]]);
    expect(changesToKeep(saved, { colorTheme: "acme.paper/paper", appearance: "light" })).toEqual([
      ["appearance.colorTheme", "acme.paper/paper"],
      ["appearance.theme", "light"],
    ]);
    expect(changesToKeep(saved, {})).toEqual([]);
  });
});

describe("appearanceFor", () => {
  it("keeps the saved appearance when it already shows the mode", () => {
    expect(appearanceFor("dark", "system", true)).toBe("system");
    expect(appearanceFor("light", "light", true)).toBe("light");
  });

  it("switches to the mode otherwise", () => {
    expect(appearanceFor("light", "system", true)).toBe("light");
    expect(appearanceFor("dark", "light", false)).toBe("dark");
  });
});

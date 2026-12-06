import { describe, expect, it } from "vitest";
import type { SettingSpec } from "@/lib/protocol";
import {
  asStringList,
  cleanList,
  filterSpecs,
  groupByCategory,
  isModified,
  jsonEqual,
  jsonSummary,
  matchesSetting,
  parseNumber,
  readAs,
  sectionEntries,
  settingsSchema,
} from "./model";

function spec(overrides: Partial<SettingSpec> & Pick<SettingSpec, "key">): SettingSpec {
  return {
    category: "Agents",
    title: overrides.key,
    description: "",
    kind: { type: "boolean" },
    default: false,
    appliesTo: "engine",
    extensionId: null,
    ...overrides,
  };
}

const theme = spec({
  key: "appearance.theme",
  category: "Appearance",
  title: "Theme",
  description: "Light, dark, or follow the system.",
  kind: {
    type: "enum",
    options: [
      { value: "system", label: "System", description: "" },
      { value: "light", label: "Light", description: "" },
      { value: "dark", label: "Dark", description: "Easy on the eyes" },
    ],
    open: false,
  },
  default: "system",
  appliesTo: "ui",
});
const fontSize = spec({
  key: "appearance.fontSize",
  category: "Appearance",
  title: "Font size",
  kind: { type: "integer", min: 11, max: 24 },
  default: 15,
});
const allowed = spec({
  key: "permissions.allow",
  category: "Permissions",
  title: "Allowed commands",
  description: "Shell commands that run without asking.",
  kind: { type: "stringList" },
  default: [],
});
const subagents = spec({ key: "agent.subagents", title: "Subagents", default: true });
const specs = [subagents, theme, fontSize, allowed];

describe("jsonEqual", () => {
  it("compares deeply, ignoring key order", () => {
    expect(jsonEqual({ a: [1, { b: null }], c: "x" }, { c: "x", a: [1, { b: null }] })).toBe(true);
    expect(jsonEqual([1, 2], [2, 1])).toBe(false);
    expect(jsonEqual({ a: 1 }, { a: 1, b: 2 })).toBe(false);
    expect(jsonEqual(null, {})).toBe(false);
    expect(jsonEqual([], {})).toBe(false);
  });
});

describe("isModified", () => {
  it("is true only when the value differs from the default", () => {
    expect(isModified(theme, "system")).toBe(false);
    expect(isModified(theme, "dark")).toBe(true);
    expect(isModified(allowed, [])).toBe(false);
    expect(isModified(allowed, ["ls"])).toBe(true);
    expect(isModified(theme, undefined)).toBe(false);
  });
});

describe("value coercion", () => {
  it("reads a value only when its JSON type matches the fallback", () => {
    expect(readAs<number>(13, 15)).toBe(13);
    expect(readAs<number>("13", 15)).toBe(15);
    expect(readAs<boolean>(undefined, true)).toBe(true);
    expect(readAs<string[]>(null, [])).toEqual([]);
  });

  it("keeps only the strings of a list", () => {
    expect(asStringList(["a", 1, "b", null])).toEqual(["a", "b"]);
    expect(asStringList("a")).toEqual([]);
  });

  it("parses numbers against type and range", () => {
    const int = { type: "integer", min: 11, max: 24 } as const;
    expect(parseNumber(" 14 ", int)).toEqual({ ok: true, value: 14 });
    expect(parseNumber("14.5", int)).toEqual({ ok: false, error: "Enter a whole number" });
    expect(parseNumber("14.5", { type: "number", min: null, max: null })).toEqual({ ok: true, value: 14.5 });
    expect(parseNumber("", int).ok).toBe(false);
    expect(parseNumber("abc", int).ok).toBe(false);
    expect(parseNumber("10", int)).toEqual({ ok: false, error: "At least 11" });
    expect(parseNumber("25", int)).toEqual({ ok: false, error: "At most 24" });
  });

  it("cleans lists: trims, drops blanks and duplicates", () => {
    expect(cleanList([" ls ", "", "git status", "ls", "  "])).toEqual(["ls", "git status"]);
  });
});

describe("search", () => {
  it("matches every word against title, description, key, category and options", () => {
    expect(matchesSetting(theme, "theme")).toBe(true);
    expect(matchesSetting(theme, "APPEARANCE dark")).toBe(true);
    expect(matchesSetting(theme, "eyes")).toBe(false);
    expect(matchesSetting(allowed, "permissions.allow")).toBe(true);
    expect(matchesSetting(allowed, "shell asking")).toBe(true);
    expect(matchesSetting(allowed, "shell theme")).toBe(false);
  });

  it("returns everything for a blank query", () => {
    expect(filterSpecs(specs, "  ")).toBe(specs);
    expect(filterSpecs(specs, "appearance").map((s) => s.key)).toEqual(["appearance.theme", "appearance.fontSize"]);
  });
});

describe("groupByCategory", () => {
  it("groups in the engine's order", () => {
    const groups = groupByCategory([subagents, theme, allowed, fontSize]);
    expect(groups.map((g) => [g.category, g.specs.map((s) => s.key)])).toEqual([
      ["Agents", ["agent.subagents"]],
      ["Appearance", ["appearance.theme", "appearance.fontSize"]],
      ["Permissions", ["permissions.allow"]],
    ]);
  });
});

describe("settingsSchema", () => {
  it("describes every setting and rejects unknown keys", () => {
    const schema = settingsSchema(specs);
    expect(schema.additionalProperties).toBe(false);
    expect(schema.properties).toMatchObject({
      "agent.subagents": { type: "boolean", default: true },
      "appearance.theme": { type: "string", enum: ["system", "light", "dark"], enumDescriptions: ["System", "Light", "Easy on the eyes"] },
      "appearance.fontSize": { type: "integer", minimum: 11, maximum: 24 },
      "permissions.allow": { type: "array", items: { type: "string" } },
    });
  });
});

describe("sectionEntries", () => {
  const sections = [
    { title: "Agents", categories: ["Agents", "Providers"] },
    { title: "Interface", categories: ["Appearance", "Editor"] },
    { title: "Extensions", categories: ["Extensions"] },
  ];
  const entry = (name: string, extension = false) => ({ name, extension });
  const layout = (entries: { name: string; extension: boolean }[], extensionsTitle = "Extensions") =>
    sectionEntries(entries, sections, extensionsTitle).map((e) => `${e.section}/${e.name}`);

  it("orders categories as the sections list them", () => {
    expect(layout([entry("Editor"), entry("Providers"), entry("Extensions"), entry("Appearance"), entry("Agents")])).toEqual([
      "Agents/Agents",
      "Agents/Providers",
      "Interface/Appearance",
      "Interface/Editor",
      "Extensions/Extensions",
    ]);
  });

  it("puts extension categories after the ones the extensions section lists, in their own order", () => {
    expect(layout([entry("Guardrails", true), entry("Extensions"), entry("Web kit", true), entry("Agents")])).toEqual([
      "Agents/Agents",
      "Extensions/Extensions",
      "Extensions/Guardrails",
      "Extensions/Web kit",
    ]);
  });

  it("keeps a core category no section names, at the end of the first section", () => {
    expect(layout([entry("Telemetry"), entry("Editor"), entry("Providers")])).toEqual(["Agents/Providers", "Agents/Telemetry", "Interface/Editor"]);
  });

  it("adds the extensions heading when no section has that title", () => {
    expect(layout([entry("Guardrails", true), entry("Agents")], "Contributed")).toEqual(["Agents/Agents", "Contributed/Guardrails"]);
  });
});

describe("jsonSummary", () => {
  it("counts lists and objects and shows plain values", () => {
    expect(jsonSummary([{ id: "muon" }])).toBe("1 item");
    expect(jsonSummary([1, 2])).toBe("2 items");
    expect(jsonSummary({ csv: "a", tsv: "b" })).toBe("2 entries");
    expect(jsonSummary({})).toBe("Empty");
    expect(jsonSummary(undefined)).toBe("Not set");
    expect(jsonSummary("x")).toBe('"x"');
  });
});

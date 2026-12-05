// Pure helpers over the engine's setting specs: comparing, searching, grouping, parsing input,
// and the JSON schema for the settings.json editor. No React, no I/O.
import type { JsonValue, Preferences, SettingKind, SettingSpec } from "@/lib/protocol";

type JsonObject = { [key: string]: JsonValue };
type JsonType = "null" | "array" | "object" | "string" | "number" | "boolean";

function jsonType(value: JsonValue): JsonType {
  if (value === null) return "null";
  if (Array.isArray(value)) return "array";
  return typeof value as "object" | "string" | "number" | "boolean";
}

function isObject(value: JsonValue): value is JsonObject {
  return jsonType(value) === "object";
}

/** Deep equality of two JSON values (key order doesn't matter). */
export function jsonEqual(a: JsonValue, b: JsonValue): boolean {
  if (a === b) return true;
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((item, i) => jsonEqual(item, b[i]));
  if (isObject(a) && isObject(b)) {
    const keys = Object.keys(a);
    return keys.length === Object.keys(b).length && keys.every((key) => key in b && jsonEqual(a[key], b[key]));
  }
  return false;
}

/** The value differs from the spec's default, i.e. the file sets it. */
export function isModified(spec: SettingSpec, value: JsonValue | undefined): boolean {
  return value !== undefined && !jsonEqual(value, spec.default);
}

/** `value` when it has the same JSON type as `fallback`, else `fallback`. */
export function readAs<T extends JsonValue>(value: JsonValue | undefined, fallback: T): T {
  return value !== undefined && jsonType(value) === jsonType(fallback) ? (value as T) : fallback;
}

/** The strings of a list value; anything else reads as empty. */
export function asStringList(value: JsonValue | undefined): string[] {
  return Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];
}

/** `prefs` with one value replaced: the optimistic state before the engine confirms. */
export function withValue(prefs: Preferences, key: string, value: JsonValue): Preferences {
  return { ...prefs, values: { ...prefs.values, [key]: value } };
}

// ---- Search & grouping ------------------------------------------------------

function searchText(spec: SettingSpec): string {
  const options = spec.kind.type === "enum" ? spec.kind.options.flatMap((o) => [o.value, o.label]) : [];
  return [spec.title, spec.description, spec.key, spec.category, ...options].join(" ");
}

/** Every word of the query appears in `text` (case-insensitive). */
export function matchesText(text: string, query: string): boolean {
  const haystack = text.toLowerCase();
  return query.toLowerCase().split(/\s+/).filter(Boolean).every((word) => haystack.includes(word));
}

/** The query matches the setting's title, description, key, category or options. */
export function matchesQuery(spec: SettingSpec, query: string): boolean {
  return matchesText(searchText(spec), query);
}

export function filterSpecs(specs: SettingSpec[], query: string): SettingSpec[] {
  return query.trim() ? specs.filter((spec) => matchesQuery(spec, query)) : specs;
}

export interface SettingGroup {
  category: string;
  specs: SettingSpec[];
}

/** Specs grouped by category, in the order the engine lists them. */
export function groupByCategory(specs: SettingSpec[]): SettingGroup[] {
  const groups = new Map<string, SettingSpec[]>();
  for (const spec of specs) {
    const group = groups.get(spec.category);
    if (group) group.push(spec);
    else groups.set(spec.category, [spec]);
  }
  return [...groups].map(([category, items]) => ({ category, specs: items }));
}

/** The extension a group's settings belong to (its category is the extension's name), or null for core. */
export function groupExtension(group: SettingGroup): string | null {
  return group.specs[0]?.extensionId ?? null;
}

/** A heading in the category nav and the categories under it, in order. */
export interface NavSection {
  title: string;
  categories: readonly string[];
}

export interface NavEntry {
  name: string;
  /** Contributed by an extension: listed under `extensionsTitle`, after the categories named there. */
  extension: boolean;
}

/**
 * The entries in nav order, each with its section. Categories named in `sections` follow that order.
 * A core category that no section names goes at the end of the first section, so a new engine
 * category still shows. Entries that tie keep their input order.
 */
export function sectionEntries<T extends NavEntry>(entries: readonly T[], sections: readonly NavSection[], extensionsTitle: string): (T & { section: string })[] {
  const place = (entry: T) => {
    const listed = entry.extension ? -1 : sections.findIndex((s) => s.categories.includes(entry.name));
    const index = entry.extension ? sections.findIndex((s) => s.title === extensionsTitle) : Math.max(listed, 0);
    const section = index === -1 ? sections.length : index;
    const rank = listed === -1 ? Infinity : sections[listed].categories.indexOf(entry.name);
    return { section, rank, title: sections[section]?.title ?? extensionsTitle };
  };
  return entries
    .map((entry, order) => ({ entry, order, ...place(entry) }))
    .sort((a, b) => a.section - b.section || a.rank - b.rank || a.order - b.order)
    .map(({ entry, title }) => ({ ...entry, section: title }));
}

// ---- Input ------------------------------------------------------------------

export type NumericKind = Extract<SettingKind, { type: "integer" | "number" }>;
export type Parsed<T> = { ok: true; value: T } | { ok: false; error: string };

/** Parses a number field against its kind's type and range. */
export function parseNumber(text: string, kind: NumericKind): Parsed<number> {
  const fail = (error: string): Parsed<number> => ({ ok: false, error });
  const trimmed = text.trim();
  const value = Number(trimmed);
  if (!trimmed || !Number.isFinite(value)) return fail("Enter a number");
  if (kind.type === "integer" && !Number.isInteger(value)) return fail("Enter a whole number");
  if (kind.min !== null && value < kind.min) return fail(`At least ${kind.min}`);
  if (kind.max !== null && value > kind.max) return fail(`At most ${kind.max}`);
  return { ok: true, value };
}

/** A list as saved: trimmed, without blanks or duplicates. */
export function cleanList(items: string[]): string[] {
  return [...new Set(items.map((item) => item.trim()).filter(Boolean))];
}

// ---- JSON schema --------------------------------------------------------------

function kindSchema(kind: SettingKind): JsonObject {
  switch (kind.type) {
    case "boolean":
      return { type: "boolean" };
    case "integer":
    case "number": {
      const schema: JsonObject = { type: kind.type };
      if (kind.min !== null) schema.minimum = kind.min;
      if (kind.max !== null) schema.maximum = kind.max;
      return schema;
    }
    case "string":
      return { type: "string" };
    case "enum":
      return {
        type: "string",
        enum: kind.options.map((o) => o.value),
        enumDescriptions: kind.options.map((o) => o.description || o.label),
      };
    case "stringList":
      return { type: "array", items: { type: "string" } };
    case "json":
      return {};
  }
}

/** A JSON schema for settings.json, so the editor can validate and complete it. */
export function settingsSchema(specs: SettingSpec[]): JsonObject {
  const properties: JsonObject = {};
  for (const spec of specs) {
    properties[spec.key] = { title: spec.title, description: spec.description, default: spec.default, ...kindSchema(spec.kind) };
  }
  return { type: "object", properties, additionalProperties: false };
}

/** A structured value in a few words, for a setting edited in settings.json: "2 items", "3 entries", or the value. */
export function jsonSummary(value: JsonValue | undefined): string {
  if (value === undefined || value === null) return "Not set";
  if (typeof value !== "object") return JSON.stringify(value);
  const [count, one, many] = Array.isArray(value) ? [value.length, "item", "items"] : [Object.keys(value).length, "entry", "entries"];
  return count === 0 ? "Empty" : `${count} ${count === 1 ? one : many}`;
}

/** Kinds that need the row's full width, so they go under the text instead of beside it. */
export function isWide(spec: SettingSpec): boolean {
  return spec.kind.type === "stringList" || (spec.kind.type === "string" && spec.kind.multiline);
}

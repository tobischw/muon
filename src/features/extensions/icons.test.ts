import { Puzzle } from "lucide-react";
import { describe, expect, it } from "vitest";
import { iconSource } from "./icons";

const manifests = import.meta.glob<string>("../../../src-tauri/resources/extensions/*/muon-extension.json", {
  eager: true,
  query: "?raw",
  import: "default",
});

/** Every "lucide:<name>" a bundled extension's manifest names. */
function bundledIcons(): string[] {
  return Object.values(manifests).flatMap((manifest) => [...manifest.matchAll(/"(lucide:[a-z0-9-]+)"/g)].map((m) => m[1]));
}

describe("iconSource", () => {
  it("knows every icon the bundled extensions use, so none falls back to the puzzle piece", () => {
    const icons = bundledIcons();
    expect(icons.length).toBeGreaterThan(0);
    const unknown = icons.filter((icon) => {
      const source = iconSource(icon);
      return source.kind === "lucide" && source.icon === Puzzle;
    });
    expect(unknown).toEqual([]);
  });
});

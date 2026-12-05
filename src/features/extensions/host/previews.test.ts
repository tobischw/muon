import { describe, expect, it } from "vitest";
import type { PreviewContribution } from "@/lib/protocol";
import { codePreviewsFor, matchesFile } from "./previews";

const code = (extensionId: string, id: string, extensions: string[], priority: "default" | "option"): PreviewContribution => ({
  form: "code",
  extensionId,
  id,
  title: id,
  extensions,
  entry: `muon-ext://localhost/${extensionId}/1.0.0/${id}.html`,
  priority,
});

describe("code previews", () => {
  it("match the end of the file name", () => {
    const csv = code("a.csv", "table", ["csv", "stats.json"], "default") as Extract<PreviewContribution, { form: "code" }>;
    expect(matchesFile(csv, "data/People.CSV")).toBe(true);
    expect(matchesFile(csv, "run.stats.json")).toBe(true);
    expect(matchesFile(csv, "other.json")).toBe(false);
    expect(matchesFile(csv, "csv/readme.md")).toBe(false);
  });

  it("let the first default win and list the rest as options", () => {
    const previews = [
      { form: "mapping", extensionId: "m.x", extensions: ["csv"], as: "code", language: null } as PreviewContribution,
      code("a.first", "grid", ["csv"], "default"),
      code("b.second", "chart", ["csv"], "default"),
      code("c.third", "raw", ["csv"], "option"),
      code("d.other", "img", ["png"], "default"),
    ];
    const { main, options } = codePreviewsFor("x.csv", previews);
    expect(main?.extensionId).toBe("a.first");
    expect(options.map((p) => p.extensionId)).toEqual(["b.second", "c.third"]);
    expect(codePreviewsFor("x.md", previews)).toEqual({ main: null, options: [] });
  });
});

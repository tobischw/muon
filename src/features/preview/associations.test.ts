import { describe, expect, it } from "vitest";
import { fileType, rememberedMode, withChoice } from "./associations";

describe("preview associations", () => {
  it("keys files by their last extension, lowercased", () => {
    expect(fileType("data/Run.CSV")).toBe("csv");
    expect(fileType("run.stats.json")).toBe("json");
    expect(fileType("Makefile")).toBeNull();
    expect(fileType(".env")).toBeNull();
  });

  it("opens a file with the remembered viewer while it's still offered", () => {
    const associations = { csv: "acme.csv/table" };
    expect(rememberedMode(associations, "a.csv", ["preview", "ext:acme.csv/table"])).toBe("ext:acme.csv/table");
    expect(rememberedMode(associations, "a.csv", ["preview", "source"])).toBeNull();
    expect(rememberedMode(associations, "a.tsv", ["preview", "ext:acme.csv/table"])).toBeNull();
  });

  it("remembers an extension viewer, forgets on Preview, and ignores Source", () => {
    expect(withChoice({}, "a.csv", "ext:acme.csv/table")).toEqual({ csv: "acme.csv/table" });
    expect(withChoice({ csv: "acme.csv/table" }, "b.csv", "ext:acme.csv/table")).toBeNull();
    expect(withChoice({ csv: "acme.csv/table", md: "x/y" }, "a.csv", "preview")).toEqual({ md: "x/y" });
    expect(withChoice({}, "a.csv", "preview")).toBeNull();
    expect(withChoice({ csv: "acme.csv/table" }, "a.csv", "source")).toBeNull();
  });
});

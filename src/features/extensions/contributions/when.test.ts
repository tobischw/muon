import { describe, expect, it } from "vitest";
import { readText } from "@/sdk/styles/read-file";
import { CONTEXT_KEYS, fileExt, isWhenClause, whenHolds, type WhenContext } from "./when";

/** The cases the engine's validator and the marketplace packer are tested against too. */
const cases = JSON.parse(readText("../../../../docs/schemas/when-clauses.json", import.meta.url)) as {
  keys: string[];
  valid: string[];
  invalid: string[];
  evaluate: { when: string; context: WhenContext; result: boolean }[];
};

describe("when clauses", () => {
  it("know the same keys as the engine", () => {
    expect([...CONTEXT_KEYS]).toEqual(cases.keys);
  });

  it("accept and refuse the shared cases", () => {
    for (const text of cases.valid) expect(isWhenClause(text), text).toBe(true);
    for (const text of cases.invalid) expect(isWhenClause(text), text).toBe(false);
  });

  it("evaluate the shared cases, && before ||", () => {
    for (const { when, context, result } of cases.evaluate) expect(whenHolds(when, context), when).toBe(result);
  });

  it("hold without a clause and never for one that isn't valid", () => {
    expect(whenHolds(undefined, {})).toBe(true);
    expect(whenHolds(null, {})).toBe(true);
    expect(whenHolds("window.top", { "thread.hasBranch": true })).toBe(false);
  });

  it("read a file's extension", () => {
    expect(fileExt("notes/a.MD")).toBe("md");
    expect(fileExt("src/app.test.tsx")).toBe("tsx");
    expect(fileExt("Makefile")).toBe("");
    expect(fileExt(".env")).toBe("");
  });
});

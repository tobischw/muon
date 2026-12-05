import { describe, expect, it } from "vitest";
import type { ExternalFilePolicy } from "@/lib/protocol";
import { allowsAllFiles, withAllFiles } from "./allow-all";

const policy = (fields: Partial<ExternalFilePolicy>) => ({ access: "ask", userAccess: null, userGlobs: [], ...fields }) as ExternalFilePolicy;

describe("allow all files", () => {
  it("adds ** once and switches to allowing reads", () => {
    expect(withAllFiles(policy({ userGlobs: ["src/**"] }))).toEqual(["allowReads", ["src/**", "**"]]);
    expect(withAllFiles(policy({ userGlobs: ["**"] }))).toEqual(["allowReads", ["**"]]);
  });

  it("knows when everything is already allowed", () => {
    expect(allowsAllFiles(policy({ access: "allowReads", userGlobs: ["**"] }))).toBe(true);
    expect(allowsAllFiles(policy({ access: "allowReads", userGlobs: ["src/**"] }))).toBe(false);
    expect(allowsAllFiles(policy({ access: "ask", userGlobs: ["**"] }))).toBe(false);
  });
});

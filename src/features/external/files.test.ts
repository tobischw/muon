import { describe, expect, it } from "vitest";
import type { ExternalFilePolicy, FileShareRequest } from "@/lib/protocol";
import { accessChoices, decisionLine, policySummary, requestTitle, sentLine, splitSecrets, withAccess, withoutGlob } from "./files";

const request: FileShareRequest = {
  id: "fr_1",
  participantId: "acme.river/river",
  files: [
    { path: "src/a.ts", bytes: 10, secret: false },
    { path: ".env", bytes: 5, secret: true },
  ],
  skipped: [],
  by: "agent",
  reason: "To review it",
  suggestedGlob: "src/**",
};

const policy: ExternalFilePolicy = {
  access: "allowReads",
  globs: ["src/**", "docs/*.md"],
  declaredAccess: "allowReads",
  declaredGlobs: ["src/**"],
  userAccess: null,
  userGlobs: ["docs/*.md"],
};

describe("reply row", () => {
  it("counts sent files", () => {
    expect(sentLine("River", [])).toBeNull();
    expect(sentLine("River", [{ path: "a", bytes: 1 }])).toBe("Sent 1 file to River");
    expect(sentLine("River", [{ path: "a", bytes: 1 }, { path: "b", bytes: 1 }])).toBe("Sent 2 files to River");
  });
});

describe("file request card", () => {
  it("says who asks and keeps secrets apart", () => {
    expect(requestTitle("River", request)).toBe("River asks for 2 files");
    expect(requestTitle("River", { ...request, by: "user" })).toBe("Send 2 files to River?");
    const { ordinary, secrets } = splitSecrets(request);
    expect(ordinary.map((f) => f.path)).toEqual(["src/a.ts"]);
    expect(secrets.map((f) => f.path)).toEqual([".env"]);
  });

  it("sums up an answer in one line", () => {
    expect(decisionLine(request, "allowAlways", "src/**")).toBe("Always allowed src/**");
    expect(decisionLine(request, "deny", null)).toBe("Declined · 2 files");
    expect(decisionLine(request, null, null)).toBe("Not answered · 2 files");
  });
});

describe("file policy", () => {
  it("summarizes and offers only meaningful choices", () => {
    expect(policySummary(policy)).toBe("Sends src/**, docs/*.md without asking");
    expect(policySummary({ ...policy, access: "never", globs: [] })).toBe("Never gets files");
    expect(policySummary({ ...policy, access: "ask", globs: [] })).toBe("Asks before sending files");
    expect(accessChoices(policy)).toEqual(["ask", "allowReads", "never"]);
    expect(accessChoices({ ...policy, declaredGlobs: [] })).toEqual(["ask", "never"]);
  });

  it("changes access or drops a glob, keeping the rest", () => {
    expect(withAccess(policy, "never")).toEqual(["never", ["docs/*.md"]]);
    expect(withAccess(policy, "allowReads")).toEqual([null, ["docs/*.md"]]);
    expect(withoutGlob({ ...policy, userAccess: "ask" }, "docs/*.md")).toEqual(["ask", []]);
  });
});

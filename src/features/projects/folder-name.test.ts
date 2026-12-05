import { describe, expect, it } from "vitest";
import { folderNameFrom } from "./folder-name";

describe("folderNameFrom", () => {
  it("keeps the first five words, lowercased and hyphenated", () => {
    expect(folderNameFrom("Build a Habit tracker: streaks, reminders & stats!")).toBe("build-a-habit-tracker-streaks");
  });

  it("drops non-ASCII and punctuation", () => {
    expect(folderNameFrom("  Café — v2 ")).toBe("caf-v2");
    expect(folderNameFrom("¿?")).toBe("");
  });

  it("leaves out @-mentions", () => {
    expect(folderNameFrom("@Mika what should we call this?")).toBe("what-should-we-call-this");
    expect(folderNameFrom("@River @agent build a todo app")).toBe("build-a-todo-app");
    expect(folderNameFrom("email me@example.com")).toBe("email-me-example-com");
  });
});

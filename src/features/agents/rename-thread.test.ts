import { describe, expect, it } from "vitest";
import { typedTitle } from "./rename-thread";

describe("typedTitle", () => {
  it("keeps one trimmed line", () => {
    expect(typedTitle("  Checkout\n retries  ", "Old")).toBe("Checkout retries");
  });

  it("saves nothing when empty or unchanged", () => {
    expect(typedTitle("   ", "Old")).toBeNull();
    expect(typedTitle(" Old ", "Old")).toBeNull();
  });
});

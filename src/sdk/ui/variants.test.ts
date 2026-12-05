import { describe, expect, it } from "vitest";
import { buttonClass } from "./variants";

describe("buttonClass", () => {
  it("draws the default button without modifiers", () => {
    expect(buttonClass(null, null)).toBe("m-button");
    expect(buttonClass("default", "default")).toBe("m-button");
    expect(buttonClass("primary", null)).toBe("m-button");
  });

  it("adds variant and size modifiers", () => {
    expect(buttonClass("outline", "sm")).toBe("m-button m-button-outline m-button-sm");
    expect(buttonClass("ghost", "icon-xs")).toBe("m-button m-button-ghost m-button-icon-xs");
  });

  it("tolerates case and whitespace", () => {
    expect(buttonClass(" Destructive ", "LG")).toBe("m-button m-button-destructive m-button-lg");
  });

  it("ignores values it doesn't know", () => {
    expect(buttonClass("fancy", "huge")).toBe("m-button");
  });
});

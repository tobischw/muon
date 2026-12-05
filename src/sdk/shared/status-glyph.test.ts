import { describe, expect, it } from "vitest";
import { glyphFor, parseAgentColor, parseStatus } from "./status-glyph";

describe("status glyph", () => {
  it("maps a status to its class and label", () => {
    expect(glyphFor("waiting")).toMatchObject({ className: "m-status m-status-waiting", label: "Needs you", color: null });
  });

  it("keeps the status color for every agent, so done is always green", () => {
    expect(glyphFor("done", 3).color).toBeNull();
    expect(glyphFor("working", 3).color).toBeNull();
  });

  it("shares a shape between thinking and working", () => {
    expect(glyphFor("thinking").shape).toBe(glyphFor("working").shape);
  });

  it("parses attributes leniently", () => {
    expect(parseStatus("failed")).toBe("failed");
    expect(parseStatus("bogus")).toBe("idle");
    expect(parseStatus(null)).toBe("idle");
    expect(parseAgentColor("2")).toBe(2);
    expect(parseAgentColor("")).toBeUndefined();
    expect(parseAgentColor("x")).toBeUndefined();
  });
});

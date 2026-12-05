import { describe, expect, it } from "vitest";
import { participantColor } from "./color";

describe("participantColor", () => {
  it("uses the declared color", () => {
    expect(participantColor({ id: "acme/river", color: "#0e7490" })).toBe("#0e7490");
  });

  it("picks the same agent color for the same id", () => {
    const picked = participantColor({ id: "acme/river", color: null });
    expect(picked).toMatch(/^var\(--agent-[0-7]\)$/);
    expect(participantColor({ id: "acme/river" })).toBe(picked);
  });
});

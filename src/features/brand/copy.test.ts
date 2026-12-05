import { describe, expect, it } from "vitest";
import { PILLARS } from "./copy";

describe("PILLARS", () => {
  it("keeps each brief to one sentence, shorter than the body", () => {
    for (const { title, brief, body } of Object.values(PILLARS)) {
      expect(brief.match(/[.!?](\s|$)/g), title).toHaveLength(1);
      expect(brief.length, title).toBeLessThan(body.length);
    }
  });
});

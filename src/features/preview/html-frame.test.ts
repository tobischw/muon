import { describe, expect, it } from "vitest";
import { htmlPreviewUrl } from "./html-frame";

describe("htmlPreviewUrl", () => {
  it("encodes the agent and path for the preview scheme", () => {
    expect(htmlPreviewUrl("t_1", "artifact:mock up.html", 3, false)).toBe(
      "muon-preview://localhost/t_1/artifact%3Amock%20up.html?v=3",
    );
    expect(htmlPreviewUrl("t_1", "site/index.html", 0, true)).toBe("http://muon-preview.localhost/t_1/site%2Findex.html?v=0");
  });
});

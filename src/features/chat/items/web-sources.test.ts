import { describe, expect, it } from "vitest";
import { hostOf } from "./web-sources";

describe("hostOf", () => {
  it("names the site", () => {
    expect(hostOf("https://www.rust-lang.org/learn")).toBe("rust-lang.org");
    expect(hostOf("https://docs.rs/serde")).toBe("docs.rs");
    expect(hostOf("not a url")).toBe("not a url");
  });
});

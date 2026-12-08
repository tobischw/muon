import { describe, expect, it } from "vitest";
import { slugOf } from "./docs/routes";
import { checkBase, normalizeBase, stripBase, withBase } from "./urls";

describe("the base path", () => {
  it("normalizes to a slash at each end", () => {
    expect(normalizeBase("/")).toBe("/");
    expect(normalizeBase("")).toBe("/");
    expect(normalizeBase("muon")).toBe("/muon/");
    expect(normalizeBase("/muon")).toBe("/muon/");
    expect(normalizeBase("//muon//")).toBe("/muon/");
  });

  it("prefixes site paths and strips them back under a subpath", () => {
    const base = "/muon/";
    expect(withBase("/", base)).toBe("/muon/");
    expect(withBase("/docs", base)).toBe("/muon/docs");
    expect(withBase("/docs/multiplayer/relays#running", base)).toBe("/muon/docs/multiplayer/relays#running");
    expect(stripBase("/muon/", base)).toBe("/");
    expect(stripBase("/muon", base)).toBe("/");
    expect(stripBase("/muon/docs/multiplayer/relays/", base)).toBe("/docs/multiplayer/relays/");
    expect(slugOf(stripBase("/muon/docs/multiplayer/relays/", base))).toBe("multiplayer/relays");
    expect(stripBase("/muonx/docs", base)).toBe("/muonx/docs");
  });

  it("leaves paths alone at a domain root", () => {
    for (const path of ["/", "/docs", "/docs/multiplayer/relays/"]) {
      expect(withBase(path, "/")).toBe(path);
      expect(stripBase(path, "/")).toBe(path);
    }
  });

  it("must agree with the site's address", () => {
    expect(() => checkBase("https://tobischw.github.io/muon", "/muon/")).not.toThrow();
    expect(() => checkBase("https://muon.dev", "/")).not.toThrow();
    expect(() => checkBase("https://tobischw.github.io/muon", "/")).toThrow(/MUON_SITE_BASE/);
    expect(() => checkBase("https://muon.dev", "/muon/")).toThrow(/MUON_SITE_BASE/);
  });
});

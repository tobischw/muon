import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { fingerprint, protocolFiles } from "./protocol-fingerprint";

/** Also hashed by the engine's tests (crates/muon-protocol/src/lib.rs): both must match it. */
const fixture: { files: { path: string; contents: string }[]; fingerprint: string } = JSON.parse(
  readFileSync(new URL("../crates/muon-protocol/build/protocol_fingerprint.fixture.json", import.meta.url), "utf8"),
);

const file = (path: string, text: string) => ({ path, contents: new TextEncoder().encode(text) });

describe("fingerprint", () => {
  it("matches the fixture the engine hashes", () => {
    expect(fingerprint(fixture.files.map((f) => file(f.path, f.contents)))).toBe(fixture.fingerprint);
  });

  it("ignores file order but not where the bytes fall", () => {
    const a = file("a.rs", "xy");
    const b = file("b.rs", "z");
    expect(fingerprint([a, b])).toBe(fingerprint([b, a]));
    expect(fingerprint([a, b])).not.toBe(fingerprint([file("a.rs", "x"), file("b.rs", "yz")]));
  });

  it("hashes the engine's protocol sources", () => {
    const files = protocolFiles(fileURLToPath(new URL("../crates/muon-protocol/src", import.meta.url)));
    expect(files.map((f) => f.path)).toContain("protocol.rs");
    expect(fingerprint(files)).toMatch(/^[0-9a-f]{12}$/);
  });
});

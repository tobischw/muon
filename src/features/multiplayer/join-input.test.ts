import { describe, expect, it } from "vitest";
import { readJoinInput } from "./join-input";

const LINK = "muon://join#c1.eyJ2IjoxfQ.c2ln.c2VjcmV0";

describe("readJoinInput", () => {
  it("finds a link, also inside a message", () => {
    expect(readJoinInput(LINK)).toEqual({ kind: "link", link: LINK });
    expect(readJoinInput(`  Join shop-app: ${LINK}\n`)).toEqual({ kind: "link", link: LINK });
  });

  it("takes only muon://join links", () => {
    expect(readJoinInput("muon://settings#c1.abc")).toEqual({ kind: "unknown" });
    expect(readJoinInput("https://join#c1.abc")).toEqual({ kind: "unknown" });
    expect(readJoinInput("muon://join/#c1.abc")).toEqual({ kind: "unknown" });
  });

  it("reads a code with or without its address", () => {
    expect(readJoinInput("7kq4 xm2p 9drt q3vb")).toEqual({ kind: "code", code: "7KQ4-XM2P-9DRT-Q3VB", address: null });
    expect(readJoinInput("7KQ4XM2P9DRTQ3VB")).toEqual({ kind: "code", code: "7KQ4-XM2P-9DRT-Q3VB", address: null });
    expect(readJoinInput("7KQ4-XM2P-9DRT-Q3VB\nwss://relay.example.org/c/h_7q2m")).toEqual({
      kind: "code",
      code: "7KQ4-XM2P-9DRT-Q3VB",
      address: "wss://relay.example.org/c/h_7q2m",
    });
  });

  it("says when it's nothing it knows", () => {
    expect(readJoinInput("   ")).toEqual({ kind: "empty" });
    expect(readJoinInput("7KQ4-XM2P-9DRT")).toEqual({ kind: "unknown" });
    expect(readJoinInput("hello there")).toEqual({ kind: "unknown" });
  });
});

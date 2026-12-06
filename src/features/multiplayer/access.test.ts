import { describe, expect, it } from "vitest";
import type { Preferences } from "@/lib/protocol";
import { lockedOff, offersSharing } from "./access";

function prefs(enabled: boolean, locked: string[] = []): Preferences {
  return { path: "", text: "", values: { "multiplayer.enabled": enabled }, specs: [], problems: [], locked };
}

describe("offersSharing", () => {
  it("offers Share and Join while shared projects are still off, since using them turns them on", () => {
    expect(offersSharing(prefs(false))).toBe(true);
    expect(offersSharing(prefs(true))).toBe(true);
    expect(offersSharing(null)).toBe(true);
  });

  it("hides them when the organization locks shared projects off", () => {
    expect(lockedOff(prefs(false, ["multiplayer.enabled"]))).toBe(true);
    expect(offersSharing(prefs(false, ["multiplayer.enabled"]))).toBe(false);
  });

  it("offers them when the organization locks shared projects on", () => {
    expect(offersSharing(prefs(true, ["multiplayer.enabled"]))).toBe(true);
    expect(offersSharing(prefs(false, ["multiplayer.relays"]))).toBe(true);
  });
});

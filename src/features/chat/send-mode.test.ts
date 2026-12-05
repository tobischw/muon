import { describe, expect, it } from "vitest";
import { sendActionFor, shortcutFor } from "./send-mode";

const chord = (mods: Partial<{ shiftKey: boolean; altKey: boolean; metaKey: boolean; ctrlKey: boolean }> = {}, key = "Enter") => ({
  key,
  shiftKey: false,
  altKey: false,
  metaKey: false,
  ctrlKey: false,
  ...mods,
});

describe("sendActionFor", () => {
  it("sends in the selected mode on Enter", () => {
    expect(sendActionFor(chord(), "steer")).toBe("steer");
    expect(sendActionFor(chord(), "queue")).toBe("queue");
    expect(sendActionFor(chord({ metaKey: true }), "steer")).toBe("steer");
  });

  it("sends in the other mode on ⌥Enter", () => {
    expect(sendActionFor(chord({ altKey: true }), "steer")).toBe("queue");
    expect(sendActionFor(chord({ altKey: true }), "queue")).toBe("steer");
  });

  it("stops and sends on ⌘⌥Enter or Ctrl⌥Enter", () => {
    expect(sendActionFor(chord({ altKey: true, metaKey: true }), "steer")).toBe("stopAndSend");
    expect(sendActionFor(chord({ altKey: true, ctrlKey: true }), "queue")).toBe("stopAndSend");
  });

  it("ignores ⇧Enter and other keys", () => {
    expect(sendActionFor(chord({ shiftKey: true }), "steer")).toBeNull();
    expect(sendActionFor(chord({ altKey: true, shiftKey: true }), "steer")).toBeNull();
    expect(sendActionFor(chord({}, "a"), "steer")).toBeNull();
  });
});

describe("shortcutFor", () => {
  it("hints Enter for the selected mode and ⌥Enter for the other", () => {
    expect(shortcutFor("steer", "steer")).toBe("↵");
    expect(shortcutFor("queue", "steer")).toBe("⌥↵");
    expect(shortcutFor("steer", "queue")).toBe("⌥↵");
  });
});

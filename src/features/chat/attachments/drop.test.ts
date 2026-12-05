// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { FILE_DROP_ATTR, guardFileDrops } from "./drop";

function fileDrag(type: "dragover" | "drop", target: EventTarget): Event {
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.defineProperty(event, "dataTransfer", { value: { types: ["Files"], dropEffect: "copy" } });
  target.dispatchEvent(event);
  return event;
}

describe("guardFileDrops", () => {
  let dispose: (() => void) | null = null;
  afterEach(() => {
    dispose?.();
    dispose = null;
    document.body.innerHTML = "";
  });

  it("blocks file drops outside a chat, and lets chat drop zones take them", () => {
    dispose = guardFileDrops();
    const zone = document.createElement("div");
    zone.setAttribute(FILE_DROP_ATTR, "");
    document.body.append(zone);

    expect(fileDrag("dragover", document.body).defaultPrevented).toBe(true);
    expect(fileDrag("dragover", zone).defaultPrevented).toBe(false);
    expect(fileDrag("drop", document.body).defaultPrevented).toBe(true);
  });

  it("removes its listeners when disposed", () => {
    guardFileDrops()();
    expect(fileDrag("dragover", document.body).defaultPrevented).toBe(false);
    expect(fileDrag("drop", document.body).defaultPrevented).toBe(false);
  });
});

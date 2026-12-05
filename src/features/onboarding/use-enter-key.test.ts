// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { ownsEnter } from "./use-enter-key";

function element(html: string, selector = "#target"): Element {
  const root = document.createElement("div");
  root.innerHTML = html;
  return root.querySelector(selector)!;
}

describe("ownsEnter", () => {
  it("leaves Enter to controls that act on it", () => {
    for (const html of [
      `<button id="target">Go</button>`,
      `<a id="target" href="#">Link</a>`,
      `<textarea id="target"></textarea>`,
      `<select id="target"></select>`,
      `<div id="target" contenteditable="true"></div>`,
      `<div id="target" role="option"></div>`,
      `<div id="target" role="menuitemradio"></div>`,
      `<input id="target" type="text">`,
      `<input id="target" type="password">`,
    ]) {
      expect(ownsEnter(element(html)), html).toBe(true);
    }
  });

  it("counts elements inside such a control, like a button's icon", () => {
    expect(ownsEnter(element(`<button><svg><path id="target"></path></svg></button>`))).toBe(true);
  });

  it("lets Enter continue from radios, checkboxes and plain content", () => {
    for (const html of [
      `<input id="target" type="radio">`,
      `<input id="target" type="checkbox">`,
      `<label><input type="radio"><span id="target">Auto-allow</span></label>`,
      `<div id="target">text</div>`,
      `<div id="target" contenteditable="false"></div>`,
    ]) {
      expect(ownsEnter(element(html)), html).toBe(false);
    }
  });

  it("is false for targets that aren't elements", () => {
    expect(ownsEnter(null)).toBe(false);
    expect(ownsEnter(window)).toBe(false);
    expect(ownsEnter(document)).toBe(false);
  });
});

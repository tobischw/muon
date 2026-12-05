import { h, MuonElement } from "./element";
import { hideFloating, makeFloating, showFloating } from "./floating";
import { parseSide } from "./placement";

/** `<muon-tooltip text="Copy" side="top">` around one element: a short label shown on hover
    and keyboard focus. The text also becomes the element's accessible description. */
export class MuonTooltip extends MuonElement {
  static observedAttributes = ["text"];

  readonly #slot = h("slot");
  readonly #bubble = h("div", { class: "m-tooltip", role: "tooltip", part: "tooltip" });

  constructor() {
    super();
    makeFloating(this.#bubble);
    this.frame.append(this.#slot, this.#bubble);
    this.addEventListener("pointerenter", () => this.#show());
    this.addEventListener("pointerleave", () => this.#hide());
    this.addEventListener("focusin", () => this.#show());
    this.addEventListener("focusout", () => this.#hide());
    this.addEventListener("pointerdown", () => this.#hide());
    this.#slot.addEventListener("slotchange", () => this.#describe());
  }

  disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#hide();
  }

  attributeChangedCallback(): void {
    this.#bubble.textContent = this.getAttribute("text") ?? "";
    this.#describe();
  }

  #anchor(): Element | null {
    return this.#slot.assignedElements()[0] ?? null;
  }

  #describe(): void {
    const text = this.getAttribute("text");
    if (text) this.#anchor()?.setAttribute("aria-description", text);
  }

  #show(): void {
    const anchor = this.#anchor();
    if (!anchor || !this.getAttribute("text")) return;
    showFloating(this.#bubble, anchor, parseSide(this.getAttribute("side"), "top"), "center");
    document.addEventListener("keydown", this.#onKey);
  }

  #hide(): void {
    hideFloating(this.#bubble);
    document.removeEventListener("keydown", this.#onKey);
  }

  readonly #onKey = (event: KeyboardEvent) => {
    if (event.key === "Escape") this.#hide();
  };
}

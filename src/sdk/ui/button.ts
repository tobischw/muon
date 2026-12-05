import { FORWARDED_ARIA, forwardAttributes, h, MuonElement } from "./element";
import { buttonClass } from "./variants";

/** `<muon-button variant size disabled type>`: a native button inside, so it is focusable and
    activates with Enter and Space. type="submit" or "reset" acts on the surrounding form. */
export class MuonButton extends MuonElement {
  static formAssociated = true;
  static observedAttributes = ["variant", "size", "disabled", ...FORWARDED_ARIA];

  readonly #internals = this.attachInternals();
  readonly #button = h("button", { type: "button", part: "control" }, [h("slot")]);

  constructor() {
    super({ delegatesFocus: true });
    this.frame.append(this.#button);
    this.#button.addEventListener("click", () => {
      const form = this.#internals.form;
      const type = this.getAttribute("type");
      if (type === "submit") form?.requestSubmit();
      else if (type === "reset") form?.reset();
    });
    this.#render();
  }

  attributeChangedCallback(): void {
    this.#render();
  }

  get disabled(): boolean {
    return this.hasAttribute("disabled");
  }

  set disabled(value: boolean) {
    this.toggleAttribute("disabled", value);
  }

  #render(): void {
    this.#button.className = buttonClass(this.getAttribute("variant"), this.getAttribute("size"));
    this.#button.disabled = this.disabled;
    forwardAttributes(this, this.#button, FORWARDED_ARIA);
  }
}

import { h, MuonElement } from "./element";
import { labelText } from "./fields";

/** `<muon-switch checked disabled name value>Label</muon-switch>`: an on/off switch whose text
    is its label. Fires `change`; submits `value` (default "on") when checked. */
export class MuonSwitch extends MuonElement {
  static formAssociated = true;
  static observedAttributes = ["checked", "disabled", "aria-label"];

  readonly #internals = this.attachInternals();
  readonly #button = h("button", { type: "button", role: "switch", class: "m-switch", part: "control" });

  constructor() {
    super({ delegatesFocus: true });
    this.frame.append(h("label", { class: "m-choice" }, [this.#button, h("slot")]));
    this.#button.addEventListener("click", () => {
      this.checked = !this.checked;
      this.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
      this.dispatchEvent(new Event("change", { bubbles: true }));
    });
  }

  connectedCallback(): void {
    super.connectedCallback();
    this.#render();
  }

  attributeChangedCallback(): void {
    this.#render();
  }

  get checked(): boolean {
    return this.hasAttribute("checked");
  }

  set checked(value: boolean) {
    this.toggleAttribute("checked", value);
  }

  get disabled(): boolean {
    return this.hasAttribute("disabled");
  }

  set disabled(value: boolean) {
    this.toggleAttribute("disabled", value);
  }

  #render(): void {
    this.#button.setAttribute("aria-checked", String(this.checked));
    this.#button.disabled = this.disabled;
    const name = this.getAttribute("aria-label") ?? labelText(this.#internals);
    if (name) this.#button.setAttribute("aria-label", name);
    else this.#button.removeAttribute("aria-label");
    this.#internals.setFormValue(this.checked ? (this.getAttribute("value") ?? "on") : null);
  }
}

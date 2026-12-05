import { h, MuonElement } from "./element";
import { nameControl, redispatchChange } from "./fields";

/** `<muon-select value name disabled>` with `<option>` (and `<optgroup>`) children: a native
    select drawn like an input. The options stay yours; the select inside mirrors them. */
export class MuonSelect extends MuonElement {
  static formAssociated = true;
  static observedAttributes = ["value", "disabled", "required", "invalid", "aria-label"];

  readonly #internals = this.attachInternals();
  readonly #select = h("select", { class: "m-select", part: "control" });
  readonly #observer = new MutationObserver(() => this.#mirror());

  constructor() {
    super({ delegatesFocus: true });
    this.frame.append(this.#select);
    this.#select.addEventListener("input", () => this.#internals.setFormValue(this.#select.value));
    redispatchChange(this.#select, this);
  }

  connectedCallback(): void {
    super.connectedCallback();
    this.#mirror();
    this.#observer.observe(this, { childList: true, subtree: true, characterData: true, attributes: true });
    nameControl(this, this.#internals, this.#select);
  }

  disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#observer.disconnect();
  }

  attributeChangedCallback(name: string, _old: string | null, value: string | null): void {
    if (name === "value") {
      if (value !== null) this.value = value;
      return;
    }
    this.#select.disabled = this.hasAttribute("disabled");
    this.#select.required = this.hasAttribute("required");
    this.#select.setAttribute("aria-invalid", String(this.hasAttribute("invalid")));
    if (this.isConnected) nameControl(this, this.#internals, this.#select);
  }

  get value(): string {
    return this.#select.value;
  }

  set value(value: string) {
    this.#select.value = value;
    this.#internals.setFormValue(this.#select.value);
  }

  #mirror(): void {
    const value = this.#select.value || this.getAttribute("value");
    const options = [...this.children].filter((el) => el instanceof HTMLOptionElement || el instanceof HTMLOptGroupElement);
    this.#select.replaceChildren(...options.map((option) => option.cloneNode(true)));
    if (value !== null && [...this.#select.options].some((o) => o.value === value)) this.#select.value = value;
    this.#internals.setFormValue(this.#select.value);
  }
}

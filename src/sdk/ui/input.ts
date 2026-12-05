import { h, MuonElement } from "./element";
import { nameControl, redispatchChange } from "./fields";

const PASSED = ["placeholder", "type", "name", "autocomplete", "maxlength", "minlength", "rows", "spellcheck"];
const FLAGS = ["disabled", "readonly", "required"];

/** `<muon-input value placeholder type name disabled readonly required invalid multiline rows>`:
    a text field (a textarea with `multiline`). It takes part in forms by its `name`. */
export class MuonInput extends MuonElement {
  static formAssociated = true;
  static observedAttributes = ["value", "invalid", "multiline", "aria-label", ...PASSED, ...FLAGS];

  readonly #internals = this.attachInternals();
  #control: HTMLInputElement | HTMLTextAreaElement = this.#create();

  constructor() {
    super({ delegatesFocus: true });
    this.frame.append(this.#control);
  }

  connectedCallback(): void {
    super.connectedCallback();
    nameControl(this, this.#internals, this.#control);
  }

  attributeChangedCallback(name: string, old: string | null, value: string | null): void {
    if (name === "multiline" && (old === null) !== (value === null)) {
      const current = this.value;
      const next = this.#create();
      this.#control.replaceWith(next);
      this.#control = next;
      this.value = current;
      return;
    }
    if (name === "value") this.value = value ?? "";
    else this.#sync();
  }

  get value(): string {
    return this.#control.value;
  }

  set value(value: string) {
    this.#control.value = value;
    this.#internals.setFormValue(value);
  }

  focus(options?: FocusOptions): void {
    this.#control.focus(options);
  }

  select(): void {
    this.#control.select();
  }

  #create(): HTMLInputElement | HTMLTextAreaElement {
    const multiline = this.hasAttribute("multiline");
    const control = multiline ? h("textarea", { class: "m-textarea", part: "control" }) : h("input", { class: "m-input", part: "control" });
    control.value = this.getAttribute("value") ?? "";
    control.addEventListener("input", () => this.#internals.setFormValue(control.value));
    redispatchChange(control, this);
    this.#sync(control);
    return control;
  }

  #sync(control = this.#control): void {
    for (const name of PASSED) {
      const value = this.getAttribute(name);
      // A textarea has no type.
      if (name === "type" && control instanceof HTMLTextAreaElement) continue;
      if (value === null) control.removeAttribute(name);
      else control.setAttribute(name, value);
    }
    for (const name of FLAGS) control.toggleAttribute(name, this.hasAttribute(name));
    control.setAttribute("aria-invalid", String(this.hasAttribute("invalid")));
    if (this.isConnected) nameControl(this, this.#internals, control);
  }
}

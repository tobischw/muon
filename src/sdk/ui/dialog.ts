import { h, MuonElement } from "./element";
import { icon, X_ICON } from "./icons";

let nextId = 0;

/** `<muon-dialog open heading="Title">` with content, and optional `slot="description"` and
    `slot="footer"` children: a modal dialog. Esc, the close button or a click outside closes
    it and fires `close`. Open it with the `open` attribute or `show()`. */
export class MuonDialog extends MuonElement {
  static observedAttributes = ["open", "heading"];

  readonly #dialog: HTMLDialogElement;
  readonly #title = h("h2", { class: "m-dialog-title", part: "title" });
  readonly #description = h("slot", { name: "description" });
  readonly #footer = h("div", { class: "m-dialog-footer", part: "footer" }, [h("slot", { name: "footer" })]);

  constructor() {
    super();
    const id = `m-dialog-${nextId++}`;
    this.#title.id = `${id}-title`;
    this.#title.append(h("slot", { name: "title" }));
    const description = h("p", { class: "m-dialog-description", id: `${id}-description` }, [this.#description]);
    const close = h("button", { type: "button", class: "m-dialog-close", "aria-label": "Close" }, [icon(X_ICON)]);
    this.#dialog = h("dialog", { class: "m-dialog", part: "dialog", "aria-labelledby": this.#title.id, "aria-describedby": description.id }, [
      h("div", { class: "m-dialog-header" }, [this.#title, description]),
      h("slot"),
      this.#footer,
      close,
    ]);
    this.frame.append(this.#dialog);

    close.addEventListener("click", () => this.close());
    // A click on the backdrop lands on the dialog itself, outside its box.
    this.#dialog.addEventListener("click", (event) => {
      if (event.target !== this.#dialog) return;
      const box = this.#dialog.getBoundingClientRect();
      const inside = event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom;
      if (!inside) this.close();
    });
    this.#dialog.addEventListener("close", () => {
      this.removeAttribute("open");
      this.dispatchEvent(new Event("close"));
    });
    for (const slot of [this.#description, this.#footer.firstElementChild as HTMLSlotElement]) {
      slot.addEventListener("slotchange", () => this.#render());
    }
  }

  connectedCallback(): void {
    super.connectedCallback();
    this.#render();
  }

  disconnectedCallback(): void {
    super.disconnectedCallback();
    if (this.#dialog.open) this.#dialog.close();
  }

  attributeChangedCallback(): void {
    this.#render();
  }

  get open(): boolean {
    return this.hasAttribute("open");
  }

  set open(value: boolean) {
    this.toggleAttribute("open", value);
  }

  show(): void {
    this.open = true;
  }

  close(): void {
    this.open = false;
  }

  #render(): void {
    const heading = this.getAttribute("heading");
    const fallback = this.#title.querySelector("slot")!;
    fallback.textContent = heading ?? "";
    this.#title.hidden = !heading && !this.querySelector(':scope > [slot="title"]');
    this.#description.parentElement!.hidden = this.#description.assignedNodes().length === 0;
    this.#footer.hidden = (this.#footer.firstElementChild as HTMLSlotElement).assignedNodes().length === 0;

    if (!this.isConnected) return;
    if (this.open && !this.#dialog.open) this.#dialog.showModal();
    else if (!this.open && this.#dialog.open) this.#dialog.close();
  }
}

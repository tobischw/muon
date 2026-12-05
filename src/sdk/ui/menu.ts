import { h, MuonElement } from "./element";
import { hideFloating, isShown, makeFloating, showFloating } from "./floating";
import { parseSide } from "./placement";
import { isRovingKey, nextIndex } from "./roving";

/** `<muon-menu-item value variant="destructive" disabled>`: one entry of a `<muon-menu>`. */
export class MuonMenuItem extends HTMLElement {
  static observedAttributes = ["disabled"];

  readonly #internals = this.attachInternals();

  constructor() {
    super();
    this.#internals.role = "menuitem";
  }

  connectedCallback(): void {
    if (!this.hasAttribute("tabindex")) this.tabIndex = -1;
    this.attributeChangedCallback();
  }

  attributeChangedCallback(): void {
    this.#internals.ariaDisabled = String(this.disabled);
  }

  get disabled(): boolean {
    return this.hasAttribute("disabled");
  }

  get value(): string {
    return this.getAttribute("value") ?? this.textContent?.trim() ?? "";
  }
}

/** `<muon-menu side="bottom">` with a `slot="trigger"` element and `<muon-menu-item>`s (an
    `<hr>` separates groups): a dropdown menu. Choosing an item fires `select` with
    `detail.value`. Arrow keys, Home, End, Enter, Space and Esc work as in Muon's menus. */
export class MuonMenu extends MuonElement {
  readonly #trigger = h("slot", { name: "trigger" });
  readonly #panel = h("div", { class: "m-menu", role: "menu", part: "menu" }, [h("slot")]);

  constructor() {
    super();
    makeFloating(this.#panel);
    this.frame.append(this.#trigger, this.#panel);

    this.#trigger.addEventListener("click", () => (this.open ? this.close() : this.show()));
    this.#trigger.addEventListener("keydown", (event) => {
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        this.show(event.key === "ArrowUp" ? "last" : "first");
      }
    });
    this.#trigger.addEventListener("slotchange", () => this.#syncTrigger());
    this.#panel.addEventListener("keydown", (event) => this.#onKey(event));
    this.#panel.addEventListener("pointermove", (event) => {
      const item = this.#itemAt(event.target);
      if (item && !item.disabled && document.activeElement !== item) item.focus();
    });
    this.#panel.addEventListener("click", (event) => {
      const item = this.#itemAt(event.target);
      if (item && !item.disabled) this.#choose(item);
    });
  }

  disconnectedCallback(): void {
    super.disconnectedCallback();
    this.close(false);
  }

  get open(): boolean {
    return isShown(this.#panel);
  }

  /** Opens the menu, focusing its first (or last) enabled item. */
  show(focus: "first" | "last" = "first"): void {
    if (!this.#place()) return;
    this.#syncTrigger();
    document.addEventListener("pointerdown", this.#onOutside, true);
    // Focus leaving the frame (a click in Muon itself) closes the menu; layout changes move it.
    window.addEventListener("blur", this.#onBlur);
    window.addEventListener("resize", this.#onLayout);
    document.addEventListener("scroll", this.#onLayout, true);
    this.#move(focus === "first" ? "Home" : "End");
  }

  close(restoreFocus = true): void {
    if (!this.open) return;
    const hadFocus = this.contains(document.activeElement);
    hideFloating(this.#panel);
    this.#syncTrigger();
    document.removeEventListener("pointerdown", this.#onOutside, true);
    window.removeEventListener("blur", this.#onBlur);
    window.removeEventListener("resize", this.#onLayout);
    document.removeEventListener("scroll", this.#onLayout, true);
    if (restoreFocus && hadFocus) (this.#triggerElement() as HTMLElement | null)?.focus();
  }

  readonly #onOutside = (event: Event) => {
    if (!event.composedPath().includes(this)) this.close(false);
  };

  readonly #onBlur = () => this.close(false);

  readonly #onLayout = () => this.#place();

  /** Shows the panel next to the trigger; false without a trigger. */
  #place(): boolean {
    const trigger = this.#triggerElement();
    if (trigger) showFloating(this.#panel, trigger, parseSide(this.getAttribute("side"), "bottom"), "start");
    return trigger !== null;
  }

  #triggerElement(): Element | null {
    return this.#trigger.assignedElements()[0] ?? null;
  }

  #syncTrigger(): void {
    const trigger = this.#triggerElement();
    trigger?.setAttribute("aria-haspopup", "menu");
    trigger?.setAttribute("aria-expanded", String(this.open));
  }

  #items(): MuonMenuItem[] {
    return [...this.querySelectorAll<MuonMenuItem>(":scope > muon-menu-item")];
  }

  #itemAt(target: EventTarget | null): MuonMenuItem | null {
    return target instanceof Element ? target.closest<MuonMenuItem>("muon-menu-item") : null;
  }

  #move(key: "ArrowDown" | "ArrowUp" | "Home" | "End"): void {
    const items = this.#items();
    const current = items.indexOf(document.activeElement as MuonMenuItem);
    const index = nextIndex(current, key, items.map((item) => !item.disabled));
    if (index !== null) items[index].focus();
  }

  #onKey(event: KeyboardEvent): void {
    if (isRovingKey(event.key)) {
      event.preventDefault();
      this.#move(event.key);
    } else if (event.key === "Enter" || event.key === " ") {
      const item = this.#itemAt(document.activeElement);
      event.preventDefault();
      if (item && !item.disabled) this.#choose(item);
    } else if (event.key === "Escape") {
      event.preventDefault();
      this.close();
    } else if (event.key === "Tab") {
      this.close(false);
    }
  }

  #choose(item: MuonMenuItem): void {
    this.close();
    this.dispatchEvent(new CustomEvent("select", { bubbles: true, detail: { value: item.value, item } }));
  }
}

// The base for ui.js components: an open shadow root that adopts the SDK's component
// stylesheet and follows the page's dark mode.
import componentCss from "../styles/shadow.css?inline";

let sheet: CSSStyleSheet | null = null;

/** One stylesheet object, shared by every shadow root. */
function componentSheet(): CSSStyleSheet {
  if (!sheet) {
    sheet = new CSSStyleSheet();
    sheet.replaceSync(componentCss);
  }
  return sheet;
}

// Tailwind's `dark:` variant matches `.dark *`, and <html class="dark"> outside a shadow root
// doesn't count as an ancestor inside it. So each root's top element mirrors the class.
const frames = new Set<HTMLElement>();
let observer: MutationObserver | null = null;

function isDark(): boolean {
  return document.documentElement.classList.contains("dark");
}

function watchTheme(frame: HTMLElement): void {
  frames.add(frame);
  frame.classList.toggle("dark", isDark());
  if (observer) return;
  observer = new MutationObserver(() => {
    const dark = isDark();
    for (const f of frames) f.classList.toggle("dark", dark);
  });
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
}

function unwatchTheme(frame: HTMLElement): void {
  frames.delete(frame);
}

/** Creates an element with attributes and children. */
export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Record<string, string> = {},
  children: (Node | string)[] = [],
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs)) el.setAttribute(name, value);
  el.append(...children);
  return el;
}

/** Attributes a component copies from its host to the control inside it, which is what
    assistive tech reads (ARIA references can't cross into a shadow root). */
export const FORWARDED_ARIA = ["aria-label", "aria-expanded", "aria-haspopup", "aria-pressed", "aria-description"];

export function forwardAttributes(from: Element, to: Element, names: readonly string[]): void {
  for (const name of names) {
    const value = from.getAttribute(name);
    if (value === null) to.removeAttribute(name);
    else to.setAttribute(name, value);
  }
}

export abstract class MuonElement extends HTMLElement {
  /** The shadow root's single top element; content goes inside it. */
  protected readonly frame: HTMLDivElement;

  constructor(options: { delegatesFocus?: boolean } = {}) {
    super();
    const root = this.attachShadow({ mode: "open", delegatesFocus: options.delegatesFocus ?? false });
    root.adoptedStyleSheets = [componentSheet()];
    this.frame = h("div", { class: "m-frame" });
    root.append(this.frame);
  }

  connectedCallback(): void {
    watchTheme(this.frame);
  }

  disconnectedCallback(): void {
    unwatchTheme(this.frame);
  }
}

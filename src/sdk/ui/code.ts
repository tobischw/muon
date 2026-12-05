import { tokenLines } from "../shared/tokenize";
import { h, MuonElement } from "./element";
import { SourceText } from "./source-text";

/** `<muon-code language="ts" line-numbers>` with code as its text (or the `text`
    attribute/property): a read-only, lightly highlighted code block. */
export class MuonCode extends MuonElement {
  static observedAttributes = ["language", "line-numbers", "text"];

  readonly #source = new SourceText(this, () => this.#render());
  readonly #code = h("code");
  readonly #pre = h("pre", { class: "m-code", part: "code" }, [this.#code]);

  constructor() {
    super();
    this.frame.append(this.#pre);
  }

  connectedCallback(): void {
    super.connectedCallback();
    this.#source.connect();
    this.#render();
  }

  disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#source.disconnect();
  }

  attributeChangedCallback(): void {
    this.#render();
  }

  get text(): string {
    return this.#source.value;
  }

  set text(value: string) {
    this.#source.value = value;
    this.#render();
  }

  #render(): void {
    this.#pre.toggleAttribute("data-line-numbers", this.hasAttribute("line-numbers"));
    const lines = tokenLines(this.#source.value, this.getAttribute("language")).map((tokens) =>
      h(
        "span",
        { class: "m-code-line" },
        tokens.map((token) => (token.kind === "text" ? token.text : h("span", { class: `m-tok-${token.kind}` }, [token.text]))),
      ),
    );
    this.#code.replaceChildren(...lines);
  }
}

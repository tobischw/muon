import { sdkUrl } from "../shared/runtime";
import { h, MuonElement } from "./element";
import { SourceText } from "./source-text";

/** What <muon-markdown> needs from react.js, which it loads on first use. */
interface ReactSdk {
  createRoot(container: Element): { render(node: unknown): void; unmount(): void };
  createElement(type: unknown, props: Record<string, unknown>): unknown;
  Markdown: unknown;
}

let reactSdk: Promise<ReactSdk> | null = null;

function loadReactSdk(): Promise<ReactSdk> {
  reactSdk ??= import(/* @vite-ignore */ sdkUrl("react.js")) as Promise<ReactSdk>;
  return reactSdk;
}

/** `<muon-markdown>` with markdown as its text (or the `text` attribute/property): rendered
    exactly like an assistant message in Muon (GitHub-flavored, no raw HTML). It loads
    react.js the first time one is shown, and links open in the browser through Muon. */
export class MuonMarkdown extends MuonElement {
  static observedAttributes = ["text"];

  readonly #source = new SourceText(this, () => this.#render());
  readonly #body = h("div", { part: "body" });
  #root: ReturnType<ReactSdk["createRoot"]> | null = null;

  constructor() {
    super();
    this.frame.append(this.#body);
  }

  connectedCallback(): void {
    super.connectedCallback();
    this.#source.connect();
    this.#render();
  }

  disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#source.disconnect();
    this.#root?.unmount();
    this.#root = null;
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

  async #render(): Promise<void> {
    if (!this.isConnected) return;
    const sdk = await loadReactSdk();
    if (!this.isConnected) return;
    this.#root ??= sdk.createRoot(this.#body);
    this.#root.render(sdk.createElement(sdk.Markdown, { text: this.#source.value }));
  }
}

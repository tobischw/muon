import { dedent } from "../shared/dedent";

/** Source text for `<muon-markdown>` and `<muon-code>`: their `text` property or attribute,
    else the element's own text (dedented), with a callback whenever it may have changed. */
export class SourceText {
  readonly #host: HTMLElement;
  readonly #observer: MutationObserver;
  #text: string | null = null;

  constructor(host: HTMLElement, onChange: () => void) {
    this.#host = host;
    this.#observer = new MutationObserver(onChange);
  }

  /** Starts following the element's own text. */
  connect(): void {
    this.#observer.observe(this.#host, { childList: true, characterData: true, subtree: true });
  }

  disconnect(): void {
    this.#observer.disconnect();
  }

  get value(): string {
    return this.#text ?? this.#host.getAttribute("text") ?? dedent(this.#host.textContent ?? "");
  }

  set value(text: string) {
    this.#text = text;
  }
}

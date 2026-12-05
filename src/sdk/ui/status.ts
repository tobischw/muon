import { glyphFor, parseAgentColor, parseStatus } from "../shared/status-glyph";
import { h, MuonElement } from "./element";

/** `<muon-status status="working" agent-color="2">`: an agent's status glyph, as in Muon's
    agent list. Neutral states (idle, done, cancelled, interrupted) take the agent's color. */
export class MuonStatus extends MuonElement {
  static observedAttributes = ["status", "agent-color"];

  #glyph: HTMLSpanElement | null = null;

  attributeChangedCallback(): void {
    this.#render();
  }

  connectedCallback(): void {
    super.connectedCallback();
    this.#render();
  }

  #render(): void {
    const glyph = glyphFor(parseStatus(this.getAttribute("status")), parseAgentColor(this.getAttribute("agent-color")));
    // A new shape is a new element, so it fades in; thinking and working keep theirs.
    if (this.#glyph?.dataset.shape !== glyph.shape) {
      const next = h("span", { role: "img", part: "glyph", "data-shape": glyph.shape });
      if (this.#glyph) this.#glyph.replaceWith(next);
      else this.frame.append(next);
      this.#glyph = next;
    }
    this.#glyph.className = glyph.className;
    this.#glyph.setAttribute("aria-label", glyph.label);
    this.#glyph.style.color = glyph.color ?? "";
  }
}

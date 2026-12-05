/**
 * Muon extension SDK: ui.js, standard web components that look like Muon.
 *
 *   <script type="module" src="muon-ext://localhost/_sdk/ui.js"></script>
 *
 * They work with any framework or none. Each draws its own parts in a shadow root with the
 * muon.css component classes and follows the page's tokens and `dark` class, which muon.js
 * keeps in step with Muon's theme; what you put inside them stays yours, styled by muon.css.
 * ui.js links muon.css itself if the page doesn't have it.
 *
 *   <muon-button variant="outline" size="sm">Cancel</muon-button>
 *   <label for="name">Name</label> <muon-input id="name" placeholder="Untitled"></muon-input>
 *   <muon-select value="b"><option value="a">A</option><option value="b">B</option></muon-select>
 *   <muon-switch checked>Notifications</muon-switch>
 *   <muon-dialog heading="Delete branch?">…<muon-button slot="footer">Delete</muon-button></muon-dialog>
 *   <muon-menu>
 *     <muon-button slot="trigger" variant="ghost">Actions</muon-button>
 *     <muon-menu-item value="rename">Rename</muon-menu-item>
 *     <hr>
 *     <muon-menu-item value="delete" variant="destructive">Delete</muon-menu-item>
 *   </muon-menu>
 *   <muon-tooltip text="Copy"><muon-button size="icon" aria-label="Copy">⧉</muon-button></muon-tooltip>
 *   <muon-status status="working"></muon-status>
 *   <muon-markdown>**Done.** Two files changed.</muon-markdown>
 *   <muon-code language="ts" line-numbers>const answer = 42;</muon-code>
 *
 * Form fields (button, input, select, switch) are form-associated: they submit under their
 * `name` and fire `input` and `change` like native controls. Each shadow root exposes its
 * main parts (`part="control"`, `part="menu"`, …) for ::part() styling.
 */

export type ButtonVariant = "default" | "primary" | "secondary" | "outline" | "ghost" | "destructive" | "link";
export type ButtonSize = "default" | "xs" | "sm" | "lg" | "icon" | "icon-xs" | "icon-sm" | "icon-lg";
export type AgentStatus = "thinking" | "working" | "waiting" | "idle" | "done" | "failed" | "cancelled" | "interrupted";
export type Side = "top" | "bottom" | "left" | "right";

/** `<muon-button variant size disabled type>`. type="submit" or "reset" acts on its form. */
export declare class MuonButton extends HTMLElement {
  disabled: boolean;
}

/** `<muon-input value placeholder type name disabled readonly required invalid multiline rows>`.
    With `multiline` it is a textarea. */
export declare class MuonInput extends HTMLElement {
  value: string;
  select(): void;
}

/** `<muon-select value name disabled required invalid>` with `<option>`/`<optgroup>` children. */
export declare class MuonSelect extends HTMLElement {
  value: string;
}

/** `<muon-switch checked disabled name value>Label</muon-switch>`. */
export declare class MuonSwitch extends HTMLElement {
  checked: boolean;
  disabled: boolean;
}

/** `<muon-dialog open heading>` with content and optional `slot="title"`, `slot="description"`
    and `slot="footer"` children. Modal; fires `close` when dismissed. */
export declare class MuonDialog extends HTMLElement {
  open: boolean;
  show(): void;
  close(): void;
}

/** Detail of `<muon-menu>`'s `select` event. */
export interface MenuSelectDetail {
  value: string;
  item: MuonMenuItem;
}

/** `<muon-menu side>` with a `slot="trigger"` element, `<muon-menu-item>`s and `<hr>` separators.
    Fires `select` (CustomEvent<MenuSelectDetail>) when an item is chosen. */
export declare class MuonMenu extends HTMLElement {
  readonly open: boolean;
  show(focus?: "first" | "last"): void;
  close(restoreFocus?: boolean): void;
}

/** `<muon-menu-item value variant="destructive" disabled>`. `value` defaults to its text. */
export declare class MuonMenuItem extends HTMLElement {
  readonly disabled: boolean;
  readonly value: string;
}

/** `<muon-tooltip text side>` around one element. */
export declare class MuonTooltip extends HTMLElement {}

/** `<muon-status status agent-color>`: an agent's status glyph; neutral states take the
    agent's color (0–7) when given. */
export declare class MuonStatus extends HTMLElement {}

/** `<muon-markdown>` with markdown as its text, or the `text` attribute/property. Rendered
    like an assistant message; loads react.js on first use. */
export declare class MuonMarkdown extends HTMLElement {
  text: string;
}

/** `<muon-code language line-numbers>` with code as its text, or the `text` attribute/property. */
export declare class MuonCode extends HTMLElement {
  text: string;
}

export declare const ELEMENTS: {
  "muon-button": typeof MuonButton;
  "muon-input": typeof MuonInput;
  "muon-select": typeof MuonSelect;
  "muon-switch": typeof MuonSwitch;
  "muon-dialog": typeof MuonDialog;
  "muon-menu": typeof MuonMenu;
  "muon-menu-item": typeof MuonMenuItem;
  "muon-tooltip": typeof MuonTooltip;
  "muon-status": typeof MuonStatus;
  "muon-markdown": typeof MuonMarkdown;
  "muon-code": typeof MuonCode;
};

declare global {
  interface HTMLElementTagNameMap {
    "muon-button": MuonButton;
    "muon-input": MuonInput;
    "muon-select": MuonSelect;
    "muon-switch": MuonSwitch;
    "muon-dialog": MuonDialog;
    "muon-menu": MuonMenu;
    "muon-menu-item": MuonMenuItem;
    "muon-tooltip": MuonTooltip;
    "muon-status": MuonStatus;
    "muon-markdown": MuonMarkdown;
    "muon-code": MuonCode;
  }
}

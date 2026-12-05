// Shared behaviour of the form-associated field components.

/** The visible text of the <label>s pointing at a field, used as the inner control's name
    when the host has no aria-label (a label's `for` can't reach into a shadow root). */
export function labelText(internals: ElementInternals): string | null {
  // `labels` is null while the element is still being constructed.
  const labels: Iterable<Node> = internals.labels ?? [];
  const text = [...labels].map((label) => label.textContent?.trim() ?? "").filter(Boolean).join(" ");
  return text || null;
}

/** Names the inner control from the host's aria-label, else from its labels. */
export function nameControl(host: HTMLElement, internals: ElementInternals, control: HTMLElement): void {
  const name = host.getAttribute("aria-label") ?? labelText(internals);
  if (name) control.setAttribute("aria-label", name);
  else control.removeAttribute("aria-label");
}

/** `change` doesn't cross a shadow boundary on its own; the host re-dispatches it. */
export function redispatchChange(control: HTMLElement, host: HTMLElement): void {
  control.addEventListener("change", () => host.dispatchEvent(new Event("change", { bubbles: true })));
}

// The few lucide icons ui.js draws itself, as SVG markup built with DOM calls.
const SVG = "http://www.w3.org/2000/svg";

type IconNode = [tag: string, attrs: Record<string, string>][];

/** lucide "x" (as in the dialog's close button). */
export const X_ICON: IconNode = [
  ["path", { d: "M18 6 6 18" }],
  ["path", { d: "m6 6 12 12" }],
];

export function icon(node: IconNode): SVGSVGElement {
  const svg = document.createElementNS(SVG, "svg");
  const attrs = { viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" };
  for (const [name, value] of Object.entries(attrs)) svg.setAttribute(name, value);
  for (const [tag, childAttrs] of node) {
    const child = document.createElementNS(SVG, tag);
    for (const [name, value] of Object.entries(childAttrs)) child.setAttribute(name, value);
    svg.append(child);
  }
  return svg;
}

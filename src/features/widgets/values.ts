// A widget's input values: what each input starts at, what the user changed, and what is sent. Pure.
import type { JsonValue, WidgetNode } from "@/lib/protocol";

export type InputNode = Extract<WidgetNode, { type: "choice" | "toggle" | "slider" | "select" | "text_input" }>;
type ChoiceNode = Extract<WidgetNode, { type: "choice" }>;
type SliderNode = Extract<WidgetNode, { type: "slider" }>;
type SelectNode = Extract<WidgetNode, { type: "select" }>;
type TextInputNode = Extract<WidgetNode, { type: "text_input" }>;

/** The user's edits, by input id. Kept across widget updates; read through the node it belongs to. */
export type Drafts = Readonly<Record<string, JsonValue>>;

/** Every node in the tree, depth first, in document order. */
function* walk(nodes: readonly WidgetNode[]): Generator<WidgetNode> {
  for (const node of nodes) {
    yield node;
    if ("children" in node) yield* walk(node.children);
  }
}

export function inputNodes(nodes: readonly WidgetNode[]): InputNode[] {
  return [...walk(nodes)].filter(isInput);
}

function isInput(node: WidgetNode): node is InputNode {
  return node.type === "choice" || node.type === "toggle" || node.type === "slider" || node.type === "select" || node.type === "text_input";
}

/** Whether a button already sends the inputs; if not, a waiting widget gets its own. */
export function hasSubmitButton(nodes: readonly WidgetNode[]): boolean {
  return [...walk(nodes)].some((node) => node.type === "button" && node.action.kind === "submit");
}

/** Chosen option labels, in the order offered. A raw value that doesn't fit falls back to the node's own. */
export function choiceValue(node: ChoiceNode, raw: JsonValue | undefined): string[] {
  const picked = isStringArray(raw) ? raw : (node.value ?? []);
  const chosen = node.options.map((o) => o.label).filter((label) => picked.includes(label));
  return node.multiple ? chosen : chosen.slice(0, 1);
}

export function toggleValue(node: Extract<WidgetNode, { type: "toggle" }>, raw: JsonValue | undefined): boolean {
  return typeof raw === "boolean" ? raw : (node.value ?? false);
}

export function sliderValue(node: SliderNode, raw: JsonValue | undefined): number {
  const value = typeof raw === "number" ? raw : (node.value ?? node.min);
  return Math.min(node.max, Math.max(node.min, value));
}

export function selectValue(node: SelectNode, raw: JsonValue | undefined): string {
  if (typeof raw === "string" && node.options.includes(raw)) return raw;
  return node.value !== null && node.options.includes(node.value) ? node.value : (node.options[0] ?? "");
}

export function textValue(node: TextInputNode, raw: JsonValue | undefined): string {
  return typeof raw === "string" ? raw : (node.value ?? "");
}

export function inputValue(node: InputNode, raw: JsonValue | undefined): JsonValue {
  switch (node.type) {
    case "choice":
      return choiceValue(node, raw);
    case "toggle":
      return toggleValue(node, raw);
    case "slider":
      return sliderValue(node, raw);
    case "select":
      return selectValue(node, raw);
    case "text_input":
      return textValue(node, raw);
  }
}

/** The values to submit: every input in the tree, by id, edited or as it started. */
export function collectValues(nodes: readonly WidgetNode[], drafts: Drafts): Record<string, JsonValue> {
  return Object.fromEntries(inputNodes(nodes).map((node) => [node.id, inputValue(node, drafts[node.id])]));
}

function isStringArray(value: JsonValue | undefined): value is string[] {
  return Array.isArray(value) && value.every((v) => typeof v === "string");
}

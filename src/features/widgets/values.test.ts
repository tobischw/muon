import { describe, expect, it } from "vitest";
import type { WidgetNode } from "@/lib/protocol";
import { choiceValue, collectValues, hasSubmitButton, inputNodes, selectValue, sliderValue, textValue, toggleValue } from "./values";

const choice = (multiple: boolean, value: string[] | null = null): Extract<WidgetNode, { type: "choice" }> => ({
  type: "choice",
  id: "env",
  label: "Environment",
  options: [
    { label: "staging", description: null },
    { label: "prod", description: null },
  ],
  multiple,
  value,
});
const slider: Extract<WidgetNode, { type: "slider" }> = { type: "slider", id: "n", label: "Workers", min: 1, max: 8, step: 1, value: 4, unit: null };
const select: Extract<WidgetNode, { type: "select" }> = { type: "select", id: "region", label: "Region", options: ["eu", "us"], value: null };
const text: Extract<WidgetNode, { type: "text_input" }> = { type: "text_input", id: "note", label: "Note", placeholder: null, multiline: null, value: null };
const toggle: Extract<WidgetNode, { type: "toggle" }> = { type: "toggle", id: "dry", label: "Dry run", value: null };

const tree: WidgetNode[] = [
  { type: "text", text: "Deploy", size: null, tone: null },
  {
    type: "card",
    title: null,
    children: [{ type: "row", gap: null, children: [choice(false, ["prod"]), toggle] }, slider],
  },
  select,
  text,
  { type: "button", label: "Go", style: null, icon: null, action: { kind: "run", command: "make deploy" } },
];

describe("inputNodes", () => {
  it("finds inputs at any depth, in document order", () => {
    expect(inputNodes(tree).map((n) => n.id)).toEqual(["env", "dry", "n", "region", "note"]);
  });
});

describe("collectValues", () => {
  it("starts every input at its own value, or a sensible empty one", () => {
    expect(collectValues(tree, {})).toEqual({ env: ["prod"], dry: false, n: 4, region: "eu", note: "" });
  });

  it("prefers the user's edits, by id", () => {
    expect(collectValues(tree, { dry: true, note: "hi", n: 6 })).toEqual({ env: ["prod"], dry: true, n: 6, region: "eu", note: "hi" });
  });

  it("ignores edits for inputs that are gone, and edits of the wrong shape", () => {
    expect(collectValues(tree, { gone: "x", dry: "yes", n: "3" })).toEqual(collectValues(tree, {}));
  });
});

describe("input values", () => {
  it("keeps only offered options, in offered order; one for a single choice", () => {
    expect(choiceValue(choice(true), ["prod", "nope", "staging"])).toEqual(["staging", "prod"]);
    expect(choiceValue(choice(false), ["prod", "staging"])).toEqual(["staging"]);
    expect(choiceValue(choice(false), 3)).toEqual([]);
  });

  it("clamps a slider to its range", () => {
    expect(sliderValue(slider, 12)).toBe(8);
    expect(sliderValue({ ...slider, value: null }, undefined)).toBe(1);
  });

  it("falls back to the select's value, then its first option, when an edit isn't offered", () => {
    expect(selectValue(select, "us")).toBe("us");
    expect(selectValue(select, "mars")).toBe("eu");
    expect(selectValue({ ...select, value: "us" }, undefined)).toBe("us");
    expect(selectValue({ ...select, options: [] }, undefined)).toBe("");
  });

  it("reads text and toggles", () => {
    expect(textValue({ ...text, value: "draft" }, undefined)).toBe("draft");
    expect(textValue(text, "")).toBe("");
    expect(toggleValue({ ...toggle, value: true }, undefined)).toBe(true);
  });
});

describe("hasSubmitButton", () => {
  it("looks for a submit action anywhere in the tree", () => {
    expect(hasSubmitButton(tree)).toBe(false);
    const submit: WidgetNode = { type: "button", label: "Send", style: null, icon: null, action: { kind: "submit" } };
    expect(hasSubmitButton([{ type: "column", gap: null, children: [submit] }])).toBe(true);
  });
});

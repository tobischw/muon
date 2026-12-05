import { describe, expect, it } from "vitest";
import type { AgentOptions, ModelInfo, Project } from "@/lib/protocol";
import { newThreadOptions, offersProjectModel, projectModel } from "./default-model";

function model(providerId: string, id: string, available = true): ModelInfo {
  return { id: `${providerId}:${id}`, label: id, provider: providerId, providerId, note: "", available, contextWindow: null, pricing: null };
}

const opus = model("anthropic", "claude-opus-5-5");
const gpt = model("openai", "gpt-5");
const keyless = model("gemini", "gemini-3", false);
const models = [opus, gpt, keyless];

function project(defaultModel?: string): Project {
  return { id: "p1", name: "muon", path: "/muon", isGit: true, defaultModel };
}

describe("projectModel", () => {
  it("uses the project's model when it has one", () => {
    expect(projectModel(project("openai:gpt-5"), opus.id, models)).toBe("openai:gpt-5");
  });

  it("falls back to the global model without one, or when its provider has no key", () => {
    expect(projectModel(project(), opus.id, models)).toBe(opus.id);
    expect(projectModel(undefined, opus.id, models)).toBe(opus.id);
    expect(projectModel(project(keyless.id), opus.id, models)).toBe(opus.id);
  });
});

describe("newThreadOptions", () => {
  it("keeps the global effort and mode", () => {
    const defaults: AgentOptions = { model: opus.id, effort: "medium", mode: "ask" };
    expect(newThreadOptions(defaults, project(gpt.id), models)).toEqual({ ...defaults, model: gpt.id });
  });
});

describe("offersProjectModel", () => {
  it("offers a new model that new threads don't use yet", () => {
    expect(offersProjectModel(opus.id, gpt.id, opus.id, models)).toBe(true);
  });

  it("doesn't offer when the model didn't change, or new threads use it already", () => {
    expect(offersProjectModel(gpt.id, gpt.id, opus.id, models)).toBe(false);
    expect(offersProjectModel(opus.id, gpt.id, gpt.id, models)).toBe(false);
  });

  it("treats a bare Anthropic id as the same model as its qualified id", () => {
    expect(offersProjectModel(gpt.id, opus.id, "claude-opus-5-5", models)).toBe(false);
    expect(offersProjectModel("claude-opus-5-5", opus.id, gpt.id, models)).toBe(false);
  });
});

import { describe, expect, it } from "vitest";
import type { ModelInfo, ModelProfileSummary, ProviderSummary } from "@/lib/protocol";
import { chosenProfile, needsKeyText, profileOptions, THREAD_PROFILE } from "./profiles";

function model(id: string, label: string): ModelInfo {
  const providerId = id.slice(0, id.indexOf(":"));
  return { id, label, provider: providerId, providerId, note: "", available: true, contextWindow: null, pricing: null };
}

function provider(id: string, name: string): ProviderSummary {
  return { id, name, api: "openai-chat", builtIn: true, path: null, keyStatus: "missing", keyEnv: null, error: null, models: [], extensionId: null, local: false, tiers: { frontier: [], standard: [], fast: [] } };
}

const models = [
  model("anthropic:claude-opus-5-5", "Claude Opus 5.5"),
  model("anthropic:claude-sonnet-5-5", "Claude Sonnet 5.5"),
  model("gemini:gemini-3.5-flash-lite", "Gemini 3.5 Flash-Lite"),
];
const providers = [provider("anthropic", "Anthropic"), provider("gemini", "Gemini"), provider("openai", "OpenAI")];

const none = { model: null, needsKeys: [] };
const mixed: ModelProfileSummary = {
  id: "muon.providers/mixed",
  title: "Claude + Gemini",
  description: "",
  frontier: { model: "anthropic:claude-opus-5-5", needsKeys: [] },
  standard: { model: "anthropic:claude-sonnet-5-5", needsKeys: [] },
  fast: { model: "gemini:gemini-3.5-flash-lite", needsKeys: [] },
};

describe("profileOptions", () => {
  it("puts following the thread's provider first", () => {
    const [first] = profileOptions([], models, providers);
    expect(first.id).toBe(THREAD_PROFILE);
    expect(first.needsKeys).toEqual([]);
  });

  it("says what each tier resolves to, by model label", () => {
    const [, option] = profileOptions([mixed], models, providers);
    expect(option.detail).toBe("Hard work: Claude Opus 5.5 · Everyday: Claude Sonnet 5.5 · Quick: Gemini 3.5 Flash-Lite");
    expect(option.needsKeys).toEqual([]);
  });

  it("leaves out tiers the profile doesn't set, and uses the id for unlisted models", () => {
    const quick = { ...mixed, frontier: none, standard: none, fast: { model: "local:qwen3", needsKeys: [] } };
    expect(profileOptions([quick], models, providers)[1].detail).toBe("Quick: qwen3");
  });

  it("collects the providers whose keys are missing, once each, by name", () => {
    const keyless = {
      ...mixed,
      standard: { model: null, needsKeys: ["gemini"] },
      fast: { model: null, needsKeys: ["gemini", "openai"] },
    };
    expect(profileOptions([keyless], models, providers)[1].needsKeys).toEqual([
      { id: "gemini", name: "Gemini" },
      { id: "openai", name: "OpenAI" },
    ]);
  });
});

describe("needsKeyText", () => {
  it("names one provider with the right article", () => {
    expect(needsKeyText(["Gemini"])).toBe("Needs a Gemini key");
    expect(needsKeyText(["OpenAI"])).toBe("Needs an OpenAI key");
  });

  it("lists several", () => {
    expect(needsKeyText(["Gemini", "OpenAI"])).toBe("Needs Gemini and OpenAI keys");
    expect(needsKeyText(["Anthropic", "Gemini", "OpenAI"])).toBe("Needs Anthropic, Gemini and OpenAI keys");
  });
});

describe("chosenProfile", () => {
  it("finds the chosen profile, and follows the thread when it's gone", () => {
    const options = profileOptions([mixed], models, providers);
    expect(chosenProfile(options, mixed.id).title).toBe("Claude + Gemini");
    expect(chosenProfile(options, "gone/profile").id).toBe(THREAD_PROFILE);
  });
});

import { describe, expect, it } from "vitest";
import type { ModelInfo, ProviderSummary } from "@/lib/protocol";
import { findModel, groupByProvider, isModel, keyStatusLabel, preferredModel, ranOnText, routedModelLabel, routedProvider, usableModelId } from "./model";

function model(providerId: string, id: string, note = "", provider = providerId): ModelInfo {
  return { id: `${providerId}:${id}`, label: id, provider, providerId, note, available: true, contextWindow: null, pricing: null };
}

describe("isModel", () => {
  const opus = model("anthropic", "claude-opus-5-5");
  const gpt = model("openai", "gpt-5");

  it("matches qualified ids", () => {
    expect(isModel(gpt, "openai:gpt-5")).toBe(true);
    expect(isModel(gpt, "anthropic:gpt-5")).toBe(false);
  });

  it("matches a stored bare id to the Anthropic model only", () => {
    expect(isModel(opus, "claude-opus-5-5")).toBe(true);
    expect(isModel(gpt, "gpt-5")).toBe(false);
  });

  it("matches a qualified id against a model listed with a bare id", () => {
    const bare = { ...gpt, id: "gpt-5" };
    expect(isModel(bare, "openai:gpt-5")).toBe(true);
    expect(isModel(bare, "gpt-5")).toBe(true);
  });

  it("keeps colons inside model ids", () => {
    const local = model("ollama", "llama3:8b");
    expect(isModel(local, "ollama:llama3:8b")).toBe(true);
    expect(isModel(local, "llama3:8b")).toBe(false);
  });

  it("finds the stored model in a list", () => {
    expect(findModel([gpt, opus], "claude-opus-5-5")).toBe(opus);
    expect(findModel([gpt, opus], "missing")).toBeUndefined();
  });
});

describe("groupByProvider", () => {
  it("groups in first-seen order and puts curated models first", () => {
    const live = model("openai", "gpt-live");
    const curated = model("openai", "gpt-5", "Smartest");
    const opus = model("anthropic", "claude-opus-5-5", "Best", "Anthropic");
    const groups = groupByProvider([live, opus, curated]);
    expect(groups.map((g) => g.providerId)).toEqual(["openai", "anthropic"]);
    expect(groups[0].models).toEqual([curated, live]);
    expect(groups[1].provider).toBe("Anthropic");
  });
});

describe("preferredModel", () => {
  it("picks the first curated model", () => {
    const provider = { models: [model("gemini", "live"), model("gemini", "pro", "Smart")] } as ProviderSummary;
    expect(preferredModel(provider)?.id).toBe("gemini:pro");
  });
});

describe("keyStatusLabel", () => {
  it("says where the key comes from", () => {
    expect(keyStatusLabel("saved", null)).toBe("Key saved");
    expect(keyStatusLabel("env", "OPENAI_API_KEY")).toBe("From $OPENAI_API_KEY");
    expect(keyStatusLabel("env", null)).toBe("From environment");
    expect(keyStatusLabel("missing", "GEMINI_API_KEY")).toBe("No key");
    expect(keyStatusLabel("notNeeded", null)).toBe("Local");
  });
});

describe("routedModelLabel", () => {
  const named = (id: string, label: string) => ({ ...model("anthropic", id), label });
  const models = [
    named("claude-opus-5-5", "Claude Opus 5.5"),
    named("claude-haiku-5-5", "Claude Haiku 5.5"),
    { ...model("openai", "gpt-6-luna"), label: "GPT-6 Luna" },
  ];

  it("is null for the thread's own model, however it's written", () => {
    expect(routedModelLabel(models, "anthropic:claude-opus-5-5", "anthropic:claude-opus-5-5")).toBeNull();
    expect(routedModelLabel(models, "anthropic:claude-opus-5-5", "claude-opus-5-5")).toBeNull();
  });

  it("drops the words the labels share", () => {
    expect(routedModelLabel(models, "anthropic:claude-haiku-5-5", "anthropic:claude-opus-5-5")).toBe("Haiku 5.5");
    expect(routedModelLabel(models, "openai:gpt-6-luna", "anthropic:claude-opus-5-5")).toBe("GPT-6 Luna");
  });

  it("falls back to the model id when it isn't listed", () => {
    expect(routedModelLabel(models, "anthropic:claude-haiku-4", "anthropic:claude-opus-5-5")).toBe("claude-haiku-4");
  });
});

describe("routedProvider", () => {
  const models = [
    { ...model("anthropic", "claude-sonnet-5-5"), provider: "Anthropic" },
    { ...model("gemini", "gemini-4-carbon"), provider: "Google Gemini" },
  ];

  it("names another provider than the thread's", () => {
    expect(routedProvider(models, "anthropic:claude-sonnet-5-5", "gemini:gemini-4-carbon")).toBe("Anthropic");
    expect(routedProvider(models, "local:qwen3", "gemini:gemini-4-carbon")).toBe("local");
  });

  it("is null for the thread's own provider, bare ids included", () => {
    expect(routedProvider(models, "anthropic:claude-sonnet-5-5", "claude-opus-5-5")).toBeNull();
    expect(routedProvider(models, "gemini:gemini-3.5-flash-lite", "gemini:gemini-4-carbon")).toBeNull();
  });
});

describe("ranOnText", () => {
  const models = [{ ...model("anthropic", "claude-haiku-5-5"), label: "Claude Haiku 5.5", provider: "Anthropic" }];

  it("names the model and its provider in words", () => {
    expect(ranOnText(models, "anthropic:claude-haiku-5-5", "Haiku 5.5")).toBe("Ran on Haiku 5.5 · Anthropic");
  });

  it("leaves the provider out when the model isn't listed", () => {
    expect(ranOnText(models, "anthropic:claude-haiku-4", "claude-haiku-4")).toBe("Ran on claude-haiku-4");
  });
});

describe("usableModelId", () => {
  const entry = (id: string, available: boolean, note = ""): ModelInfo => ({
    id, label: id, provider: "p", providerId: "p", note, available, contextWindow: null, pricing: null,
  });
  it("keeps a usable choice", () => {
    expect(usableModelId([entry("p:a", true), entry("p:b", true, "curated")], "p:a")).toBe("p:a");
  });
  it("picks the first usable curated model when the choice is empty or can't be used", () => {
    const models = [entry("p:x", false, "curated"), entry("p:live", true), entry("p:best", true, "curated")];
    expect(usableModelId(models, "")).toBe("p:best");
    expect(usableModelId(models, "p:x")).toBe("p:best");
  });
  it("leaves it alone while nothing can be used", () => {
    expect(usableModelId([entry("p:x", false)], "")).toBe("");
  });
});

import { describe, expect, it } from "vitest";
import type {
  JsonValue,
  KeyStatus,
  ModelInfo,
  ModelProfileSummary,
  ProviderSummary,
  TierModel,
} from "@/lib/protocol";
import {
  autoTitle,
  canSave,
  draftFrom,
  draftFromSummary,
  ownProfileOf,
  providersNeedingKeys,
  readOwnProfiles,
  removeProfile,
  saveDraft,
  tierPicks,
  toggleTier,
} from "./profile-builder";

function model(id: string, label: string): ModelInfo {
  const providerId = id.slice(0, id.indexOf(":"));
  return {
    id,
    label,
    provider: providerId,
    providerId,
    note: "",
    available: true,
    contextWindow: null,
    pricing: null,
  };
}

const family = (entry: string, model: string): TierModel => ({ entry, model });

function provider(
  id: string,
  name: string,
  keyStatus: KeyStatus,
  tiers: Partial<ProviderSummary["tiers"]> = {},
): ProviderSummary {
  return {
    id,
    name,
    api: "openai-chat",
    builtIn: true,
    path: null,
    keyStatus,
    keyEnv: null,
    error: null,
    models: [],
    extensionId: null,
    tiers: { frontier: [], standard: [], fast: [], ...tiers },
  };
}

const models = [
  model("anthropic:claude-opus-5-5", "Claude Opus 5.5"),
  model("anthropic:claude-haiku-5-5", "Claude Haiku 5.5"),
  model("gemini:gemini-3.5-flash-lite", "Gemini 3.5 Flash-Lite"),
];
const anthropic = provider("anthropic", "Anthropic", "saved", {
  frontier: [family("anthropic:claude-opus-*", "anthropic:claude-opus-5-5")],
  fast: [family("anthropic:claude-haiku-*", "anthropic:claude-haiku-5-5")],
});
const gemini = provider("gemini", "Gemini", "env", {
  fast: [family("gemini:gemini-*-flash-lite", "gemini:gemini-3.5-flash-lite")],
});
const openai = provider("openai", "OpenAI", "missing", {
  fast: [family("openai:gpt-*-luna", "openai:gpt-6-luna")],
});
const providers = [anthropic, gemini, openai];

describe("tierPicks", () => {
  it("offers the families of providers with a key, labelled by model", () => {
    expect(tierPicks(providers, models, "fast")).toEqual([
      {
        entry: "anthropic:claude-haiku-*",
        model: "anthropic:claude-haiku-5-5",
        label: "Claude Haiku 5.5",
        provider: "Anthropic",
      },
      {
        entry: "gemini:gemini-*-flash-lite",
        model: "gemini:gemini-3.5-flash-lite",
        label: "Gemini 3.5 Flash-Lite",
        provider: "Gemini",
      },
    ]);
    expect(tierPicks(providers, models, "standard")).toEqual([]);
  });

  it("lists the providers that need a key", () => {
    expect(providersNeedingKeys(providers).map((p) => p.id)).toEqual([
      "openai",
    ]);
  });
});

describe("drafts", () => {
  it("reads own profiles and skips malformed ones", () => {
    const value: JsonValue = [
      { id: "a", title: "A", tiers: { fast: "gemini:x" } },
      { id: 3, title: "B", tiers: {} },
      "junk",
    ];
    expect(readOwnProfiles(value).map((p) => p.id)).toEqual(["a"]);
    expect(readOwnProfiles(undefined)).toEqual([]);
    expect(ownProfileOf(readOwnProfiles(value), "user/a")?.title).toBe("A");
    expect(
      ownProfileOf(readOwnProfiles(value), "muon.providers/a"),
    ).toBeUndefined();
  });

  it("edits a profile's tiers as lists, keeping entries it doesn't touch", () => {
    const draft = draftFrom({
      id: "a",
      title: "A",
      tiers: { frontier: ["x:1", "y:2"], fast: "gemini:f" },
    });
    expect(draft.tiers).toEqual({
      frontier: ["x:1", "y:2"],
      standard: [],
      fast: ["gemini:f"],
    });

    const picked = toggleTier(draft, "fast", "anthropic:claude-haiku-*");
    expect(picked.tiers.fast).toEqual(["anthropic:claude-haiku-*"]);
    expect(picked.tiers.frontier).toEqual(["x:1", "y:2"]);
    expect(
      toggleTier(picked, "fast", "anthropic:claude-haiku-*").tiers.fast,
    ).toEqual([]);
  });

  it("copies another profile, following families where it can", () => {
    const summary: ModelProfileSummary = {
      id: "muon.providers/mixed",
      title: "Mixed",
      description: "",
      frontier: { model: "anthropic:claude-opus-5-5", needsKeys: [] },
      standard: { model: null, needsKeys: [] },
      fast: { model: "openrouter:qwen/qwen3", needsKeys: [] },
    };
    expect(draftFromSummary(summary, providers)).toEqual({
      id: null,
      title: "",
      tiers: {
        frontier: ["anthropic:claude-opus-*"],
        standard: [],
        fast: ["openrouter:qwen/qwen3"],
      },
    });
  });

  it("titles a draft by the providers it uses", () => {
    const draft = draftFrom();
    expect(autoTitle(draft, providers)).toBe("My profile");
    const mixed = toggleTier(
      toggleTier(draft, "frontier", "anthropic:claude-opus-*"),
      "fast",
      "gemini:x",
    );
    expect(autoTitle(mixed, providers)).toBe("Anthropic and Gemini");
    expect(
      autoTitle(toggleTier(mixed, "standard", "openai:y"), providers),
    ).toBe("Anthropic, OpenAI and Gemini");
  });
});

describe("saving", () => {
  it("needs at least one tier", () => {
    expect(canSave(draftFrom())).toBe(false);
    expect(canSave(toggleTier(draftFrom(), "fast", "gemini:x"))).toBe(true);
  });

  it("adds a new profile under a free id and writes single entries as strings", () => {
    const existing = [
      { id: "anthropic-and-gemini", title: "Old", tiers: { fast: "gemini:x" } },
    ];
    const draft = toggleTier(
      toggleTier(draftFrom(), "frontier", "anthropic:claude-opus-*"),
      "fast",
      "gemini:x",
    );
    const { profiles, saved } = saveDraft(existing, draft, providers);
    expect(saved).toEqual({
      id: "anthropic-and-gemini-2",
      title: "Anthropic and Gemini",
      tiers: { frontier: "anthropic:claude-opus-*", fast: "gemini:x" },
    });
    expect(profiles).toEqual([...existing, saved]);
  });

  it("replaces the profile it edits in place and removes by id", () => {
    const existing = [
      { id: "a", title: "A", description: "Mine", tiers: { fast: "gemini:x" } },
      { id: "b", title: "B", tiers: { fast: "gemini:y" } },
    ];
    const draft = {
      ...toggleTier(draftFrom(existing[0]), "standard", "anthropic:s"),
      title: " Renamed ",
    };
    const { profiles } = saveDraft(existing, draft, providers);
    expect(profiles[0]).toEqual({
      id: "a",
      title: "Renamed",
      description: "Mine",
      tiers: { standard: "anthropic:s", fast: "gemini:x" },
    });
    expect(profiles[1]).toBe(existing[1]);
    expect(removeProfile(profiles, "a").map((p) => p.id)).toEqual(["b"]);
  });
});

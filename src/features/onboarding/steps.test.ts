import { describe, expect, it } from "vitest";
import type { KeyStatus, ProviderSummary } from "@/lib/protocol";
import { initialChoice, planSteps } from "./steps";

describe("planSteps", () => {
  it("asks for a key only without one, and for a folder only without projects", () => {
    expect(planSteps(false, false)).toEqual(["welcome", "key", "defaults", "folder"]);
    expect(planSteps(true, false)).toEqual(["welcome", "defaults", "folder"]);
    expect(planSteps(false, true)).toEqual(["welcome", "key", "defaults"]);
  });

  it("always confirms the defaults, which is what completes onboarding", () => {
    expect(planSteps(true, true)).toEqual(["welcome", "defaults"]);
  });
});

const provider = (id: string, keyStatus: KeyStatus, error: string | null = null) =>
  ({ id, name: id, keyStatus, keyEnv: null, error, models: [] }) as unknown as ProviderSummary;

describe("initialChoice", () => {
  it("keeps the default model's provider when it's ready", () => {
    const providers = [provider("openai", "env"), provider("anthropic", "saved")];
    expect(initialChoice(providers, "anthropic")?.id).toBe("anthropic");
  });

  it("prefers a provider with a key over the default model's keyless one", () => {
    const providers = [provider("anthropic", "missing"), provider("ollama", "notNeeded"), provider("openai", "env")];
    expect(initialChoice(providers, "anthropic")?.id).toBe("ollama");
  });

  it("falls back to the default model's provider when none is ready", () => {
    const providers = [provider("openai", "missing"), provider("anthropic", "missing")];
    expect(initialChoice(providers, "anthropic")?.id).toBe("anthropic");
  });

  it("skips providers whose file failed to load", () => {
    const providers = [provider("broken", "saved", "bad JSON"), provider("openai", "env")];
    expect(initialChoice(providers, "broken")?.id).toBe("openai");
  });

  it("takes the first provider when the default model's isn't listed, and nothing when none are", () => {
    expect(initialChoice([provider("openai", "missing"), provider("gemini", "missing")], "anthropic")?.id).toBe("openai");
    expect(initialChoice([], "anthropic")).toBeUndefined();
  });
});

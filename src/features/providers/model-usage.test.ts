import { describe, expect, it } from "vitest";
import type { ModelInfo } from "@/lib/protocol";
import { frequentModels } from "./model-usage";
import { withoutModels, groupByProvider } from "./model";

function model(id: string, available = true): ModelInfo {
  const [providerId] = id.split(":");
  return { id, label: id, provider: providerId, providerId, note: "", available, contextWindow: null, pricing: null };
}

const opus = model("anthropic:claude-opus-5-5");
const sonnet = model("anthropic:claude-sonnet-5-5");
const gpt = model("openai:gpt-5");
const keyless = model("gemini:gemini-3-pro", false);
const models = [opus, sonnet, gpt, keyless];

describe("frequentModels", () => {
  it("orders by use, the more recent first on a tie", () => {
    const uses = {
      [gpt.id]: { count: 2, lastUsed: 10 },
      [sonnet.id]: { count: 5, lastUsed: 1 },
      [opus.id]: { count: 2, lastUsed: 20 },
    };
    expect(frequentModels(uses, models)).toEqual([sonnet, opus, gpt]);
  });

  it("adds up a bare and a qualified id for one model", () => {
    const uses = { "claude-opus-5-5": { count: 2, lastUsed: 1 }, [opus.id]: { count: 2, lastUsed: 2 }, [gpt.id]: { count: 3, lastUsed: 3 } };
    expect(frequentModels(uses, models)).toEqual([opus, gpt]);
  });

  it("skips models that are gone or have no key", () => {
    const uses = { "openai:retired": { count: 9, lastUsed: 1 }, [keyless.id]: { count: 9, lastUsed: 1 }, [gpt.id]: { count: 1, lastUsed: 1 } };
    expect(frequentModels(uses, models)).toEqual([gpt]);
  });

  it("keeps to the limit", () => {
    const uses = { [opus.id]: { count: 3, lastUsed: 1 }, [sonnet.id]: { count: 2, lastUsed: 1 }, [gpt.id]: { count: 1, lastUsed: 1 } };
    expect(frequentModels(uses, models, 2)).toEqual([opus, sonnet]);
  });
});

describe("withoutModels", () => {
  it("leaves out models listed elsewhere and drops emptied groups", () => {
    const groups = withoutModels(groupByProvider(models), [gpt, opus]);
    expect(groups.map((g) => [g.providerId, g.models.map((m) => m.id)])).toEqual([
      ["anthropic", [sonnet.id]],
      ["gemini", [keyless.id]],
    ]);
  });
});

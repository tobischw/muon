import { describe, expect, it } from "vitest";
import type { KeyCommandInfo, ProviderSummary } from "@/lib/protocol";
import { commandSource, isChanged, isLocked, rerunText, takesKeyCommand, testResultText } from "./key-command";

function provider(overrides: Partial<ProviderSummary> = {}): ProviderSummary {
  return {
    id: "openai",
    name: "OpenAI",
    api: "openai-responses",
    builtIn: true,
    path: null,
    keyStatus: "missing",
    keyEnv: "OPENAI_API_KEY",
    error: null,
    models: [],
    tiers: { frontier: [], standard: [], fast: [] },
    extensionId: "muon.providers",
    local: false,
    ...overrides,
  };
}

function command(overrides: Partial<KeyCommandInfo> = {}): KeyCommandInfo {
  return { command: "op read op://Work/OpenAI/credential", setting: "auth.commands", byOrganization: false, locked: false, ...overrides };
}

describe("key commands in Settings", () => {
  it("are offered to providers that send a key and whose file works", () => {
    expect(takesKeyCommand(provider())).toBe(true);
    expect(takesKeyCommand(provider({ keyStatus: "saved" }))).toBe(true);
    expect(takesKeyCommand(provider({ keyStatus: "notNeeded" }))).toBe(false);
    expect(takesKeyCommand(provider({ error: "bad file" }))).toBe(false);
  });

  it("say when the organization set or locked one", () => {
    expect(commandSource(provider())).toBeNull();
    expect(commandSource(provider({ keyCommand: command() }))).toBeNull();
    expect(commandSource(provider({ keyCommand: command({ byOrganization: true }) }))).toBe("From your organization");
    const locked = provider({ keyCommand: command({ byOrganization: true, locked: true }) });
    expect(commandSource(locked)).toBe("Set by your organization");
    expect(isLocked(locked)).toBe(true);
    expect(isLocked(provider())).toBe(false);
  });

  it("count a draft as a change only when it differs from the saved command", () => {
    const saved = provider({ keyStatus: "command", keyCommand: command() });
    expect(isChanged("  op read op://Work/OpenAI/credential ", saved)).toBe(false);
    expect(isChanged("op read op://Work/OpenAI/other", saved)).toBe(true);
    expect(isChanged("", provider())).toBe(false);
    expect(isChanged("vault kv get -field=key secret/openai", provider())).toBe(true);
  });

  it("say how long a key is used", () => {
    expect(rerunText(300)).toBe("Runs again after 5 minutes");
    expect(rerunText(60)).toBe("Runs again after 1 minute");
    expect(rerunText(3600)).toBe("Runs again after 1 hour");
    expect(rerunText(90)).toBe("Runs again after 90 seconds");
    expect(rerunText(0)).toBe("Runs for every request");
  });

  it("show a test's key only as the engine masked it", () => {
    expect(testResultText({ ok: true, masked: "sk-…abcd" })).toBe("Got a key (sk-…abcd)");
    expect(testResultText({ ok: false, error: "`op read x` failed with exit code 1." })).toBe("`op read x` failed with exit code 1.");
  });
});

// A provider's key command (`auth.command`) as Settings shows it: whether it can be set or
// changed here, where it comes from, how long its keys are used, and what a test found. Pure.
import type { ProviderSummary } from "@/lib/protocol";

/** Seconds a key from a command is used before the command runs again (0: every request). */
export const KEY_COMMAND_TTL_SETTING = "auth.commandTtlSeconds";
export const DEFAULT_KEY_COMMAND_TTL = 300;

/** Whether a command can give the provider its key: its file works and it sends a key at all. */
export function takesKeyCommand(provider: ProviderSummary): boolean {
  return provider.error === null && provider.keyStatus !== "notNeeded";
}

/** The organization locked it in managed.json: shown, tested, never changed here. */
export function isLocked(provider: ProviderSummary): boolean {
  return provider.keyCommand?.locked ?? false;
}

/** Where the command comes from, when it isn't the user's own: null for theirs. */
export function commandSource(provider: ProviderSummary): string | null {
  const command = provider.keyCommand;
  if (!command?.byOrganization) return null;
  return command.locked ? "Set by your organization" : "From your organization";
}

/** The field holds something other than the saved command, so Save changes it. */
export function isChanged(draft: string, provider: ProviderSummary): boolean {
  return draft.trim() !== (provider.keyCommand?.command ?? "");
}

/** How long a key from a command is used: "Runs again after 5 minutes". */
export function rerunText(seconds: number): string {
  if (seconds <= 0) return "Runs for every request";
  const [amount, unit] = seconds % 3600 === 0 ? [seconds / 3600, "hour"] : seconds % 60 === 0 ? [seconds / 60, "minute"] : [seconds, "second"];
  return `Runs again after ${amount} ${unit}${amount === 1 ? "" : "s"}`;
}

/** What a test of the command found: the key masked by the engine (`sk-…abcd`), or why it failed. */
export type TestResult = { ok: true; masked: string } | { ok: false; error: string };

export function testResultText(result: TestResult): string {
  return result.ok ? `Got a key (${result.masked})` : result.error;
}

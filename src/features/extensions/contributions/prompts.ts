// Prompt commands' text, with what it names filled in, and the ones the composer offers after `/`
// (`commands[].slash`) next to skills. Pure.
import type { CommandContribution } from "@/lib/protocol";
import type { SlashOption } from "@/features/skills/slash";
import { whenHolds, type WhenContext } from "./when";

/** `{{thread.title}}` becomes the title of the thread it's for; empty without one (engine/commands/mod.rs). */
export function fillPrompt(text: string, threadTitle: string | null): string {
  return text.replaceAll("{{thread.title}}", threadTitle ?? "");
}

/** Prompt commands with a `/` name whose `when` holds, as rows of the `/` menu. */
export function slashCommandOptions(commands: readonly CommandContribution[], context: WhenContext, threadTitle: string | null): SlashOption[] {
  return commands.flatMap((command): SlashOption[] => {
    const { action, slash } = command;
    if (!slash || action.kind !== "prompt" || !whenHolds(command.when, context)) return [];
    return [{ kind: "command", name: slash, description: command.title, hint: null, source: command.category, text: fillPrompt(action.text, threadTitle) }];
  });
}

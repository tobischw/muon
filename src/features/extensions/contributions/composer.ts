// Which contributed composer actions get a button and which go under "…". Pure.
import type { CommandContribution, ComposerAction } from "@/lib/protocol";

/** Buttons each extension may show before the rest overflow. */
export const BUTTONS_PER_EXTENSION = 2;

export interface ComposerButton {
  command: CommandContribution;
  icon: string | null;
}

/** Actions whose command exists, the first two of each extension shown, the rest in the overflow. */
export function composerButtons(actions: readonly ComposerAction[], commands: readonly CommandContribution[]): { shown: ComposerButton[]; overflow: ComposerButton[] } {
  const byId = new Map(commands.map((c) => [c.id, c]));
  const perExtension = new Map<string, number>();
  const shown: ComposerButton[] = [];
  const overflow: ComposerButton[] = [];
  for (const action of actions) {
    const command = byId.get(action.command);
    if (!command) continue;
    const count = perExtension.get(action.extensionId) ?? 0;
    perExtension.set(action.extensionId, count + 1);
    (count < BUTTONS_PER_EXTENSION ? shown : overflow).push({ command, icon: action.icon });
  }
  return { shown, overflow };
}

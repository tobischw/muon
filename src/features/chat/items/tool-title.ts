// What a tool row says. The agent's own description when it gave one ("Check repo status"); for a
// shell command without one, a phrase for it rather than the raw command line; otherwise the
// engine's title. The command itself stays a hover or a click away. Display only. Pure.
import type { ToolCall } from "@/lib/protocol";
import { commandPhrase } from "./command-phrase";

/** The shell tool, whose title would otherwise be its command line. */
const SHELL_TOOL = "bash";

export function callTitle(call: ToolCall): string {
  if (call.description) return call.description;
  const command = commandOf(call);
  if (command === null) return call.title;
  const phrase = commandPhrase(command);
  // A background command keeps running: it's started, not run.
  return startsInBackground(call) ? phrase.replace(/^Run /, "Start ") : phrase;
}

/** The command line a shell call runs, for its tooltip; null for other tools. */
export function commandOf(call: ToolCall): string | null {
  if (call.name !== SHELL_TOOL) return null;
  return call.detail ?? call.title.replace(/^(Run|Start) /, "");
}

/** The engine titles a background command "Start …" and a foreground one "Run …". */
export function startsInBackground(call: ToolCall): boolean {
  return call.name === SHELL_TOOL && call.title.startsWith("Start ");
}

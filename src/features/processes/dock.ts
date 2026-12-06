// What the process dock above the composer says while it's closed. Pure.
import type { ProcessInfo } from "@/lib/protocol";
import { processLabel } from "./processes";

/** Commands named in the closed line before the rest are left to "…". */
const NAMED = 3;

/** The closed dock's line: one process by its command (a terminal by what runs in it); several by count, then their commands. */
export type DockSummary = { kind: "one"; command: string } | { kind: "many"; count: string; commands: string };

export function dockSummary(shown: readonly ProcessInfo[]): DockSummary {
  if (shown.length === 1) return { kind: "one", command: processLabel(shown[0], 80) };
  const named = shown.slice(0, NAMED).map((p) => processLabel(p, 24));
  return {
    kind: "many",
    count: `${shown.length} processes running`,
    commands: [...named, ...(shown.length > NAMED ? ["…"] : [])].join(", "),
  };
}

/** Every port the processes announced, once each, in order: the closed dock links to them. */
export function dockPorts(shown: readonly ProcessInfo[]): number[] {
  return [...new Set(shown.flatMap((p) => p.ports))];
}

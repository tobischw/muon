// The notice for extensions whose guard hooks can't run (their summary's `guardOff`): what it says
// and what fixes it. Pure.
import type { ExtensionSummary } from "@/lib/protocol";

export interface GuardNotice {
  extensionId: string;
  /** "Guardrails can't run: node isn't installed. …" */
  text: string;
  /** The runtime "Set up" installs, or null when no runtime would fix it. */
  runtime: string | null;
}

/** One notice per active extension whose guard is off, in list order. */
export function guardNotices(extensions: readonly ExtensionSummary[]): GuardNotice[] {
  return extensions.flatMap((extension) => {
    const off = extension.guardOff;
    if (!off || extension.status !== "active") return [];
    return [
      {
        extensionId: extension.id,
        text: `${extension.displayName} can't run: ${off.reason}. What it checks is blocked; the rest runs unchecked.`,
        runtime: off.runtime,
      },
    ];
  });
}

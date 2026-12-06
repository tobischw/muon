// The panels that can be shown again from ⌘K, a group's "+" menu and the empty dock: Muon's
// standalone panels, then the ones active extensions contribute.
import { useMemo } from "react";
import { useExtensions } from "@/features/extensions/store";
import type { ExtensionSummary, PanelContribution } from "@/lib/protocol";
import { panelTitle, STANDALONE_KINDS, type PanelSpec } from "./panels";

export interface PanelEntry {
  key: string;
  spec: PanelSpec;
  title: string;
  /** The extension's name, when another entry has the same title. */
  detail: string | null;
  /** The contributed icon ("lucide:<name>" or a data: URL); null for Muon's own panels. */
  icon: string | null;
  /** Shows a project or thread, so it's offered only with a project open. */
  needsProject: boolean;
}

function builtIn(kind: (typeof STANDALONE_KINDS)[number]): PanelEntry {
  return { key: kind, spec: { kind }, title: panelTitle({ kind }), detail: null, icon: null, needsProject: true };
}

const BUILT_IN: PanelEntry[] = STANDALONE_KINDS.map(builtIn);

export function panelEntries(panels: readonly PanelContribution[], extensions: readonly ExtensionSummary[]): PanelEntry[] {
  const names = new Map(extensions.map((e) => [e.id, e.displayName]));
  const contributed = [...panels]
    .sort((a, b) => a.title.localeCompare(b.title))
    .map((panel) => ({
      key: `extension:${panel.extensionId}/${panel.id}`,
      spec: { kind: "extension", extensionId: panel.extensionId, panelId: panel.id, title: panel.title } as const,
      title: panel.title,
      detail: names.get(panel.extensionId) ?? panel.extensionId,
      icon: panel.icon,
      needsProject: panel.scope !== "global",
    }));
  const entries = [...BUILT_IN, ...contributed];
  const shared = (title: string) => entries.filter((e) => e.title.toLowerCase() === title.toLowerCase()).length > 1;
  return entries.map((entry) => ({ ...entry, detail: entry.detail && shared(entry.title) ? entry.detail : null }));
}

/** How ⌘K offers an entry: "Show Files", but "New browser tab" and "New terminal", since each one is a new one. */
export function paletteLabel(entry: PanelEntry): string {
  if (entry.spec.kind === "browser") return "New browser tab";
  if (entry.spec.kind === "terminal") return "New terminal";
  return `Show ${entry.title}`;
}

/** The entries, following installs, enabling and disabling as they happen. */
export function usePanelEntries(): PanelEntry[] {
  const panels = useExtensions((s) => s.contributions?.panels);
  const extensions = useExtensions((s) => s.list?.extensions);
  return useMemo(() => panelEntries(panels ?? [], extensions ?? []), [panels, extensions]);
}

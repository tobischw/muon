// Who a frame is, from Muon's own records (the contributions and settings the engine reported),
// never from anything the frame says.
import { useMemo } from "react";
import type { FrameContext } from "@/lib/extension-host-api";
import type { ExtensionList, Preferences, UiContributions } from "@/lib/protocol";
import { usePreferences } from "@/features/preferences/store";
import { useExtensions } from "../store";
import type { FrameIdentity } from "./permissions";

/** Null when the extension isn't active, so no frame of it may run. */
export function frameIdentity(
  extensionId: string,
  surface: FrameContext["surface"],
  contributions: UiContributions | null,
  list: ExtensionList | null,
  prefs: Preferences | null,
): FrameIdentity | null {
  const granted = contributions?.granted[extensionId];
  if (!contributions || !granted) return null;
  return {
    extensionId,
    version: list?.extensions.find((e) => e.id === extensionId)?.version ?? "",
    surface,
    granted,
    ownSettings: prefs?.specs.filter((s) => s.extensionId === extensionId).map((s) => s.key) ?? [],
    ownPanels: contributions.panels.filter((p) => p.extensionId === extensionId).map((p) => p.id),
    ownStatusItems: contributions.statusItems.filter((s) => s.extensionId === extensionId).map((s) => s.id),
    ownThreadMarks: contributions.threadMarks.filter((m) => m.extensionId === extensionId).map((m) => m.id),
  };
}

/**
 * The frame's identity, and a key that changes when the frame must reload: a new version, a dev
 * reload, or a change in what it was granted.
 */
export function useFrameIdentity(extensionId: string, surface: FrameContext["surface"]): { identity: FrameIdentity | null; reloadKey: string } {
  const contributions = useExtensions((s) => s.contributions);
  const list = useExtensions((s) => s.list);
  const prefs = usePreferences((s) => s.prefs);
  const identity = useMemo(() => frameIdentity(extensionId, surface, contributions, list, prefs), [extensionId, surface, contributions, list, prefs]);
  const summary = list?.extensions.find((e) => e.id === extensionId);
  const reloadKey = identity ? `${identity.version}:${summary?.reloadedAt ?? ""}:${identity.granted.join(",")}` : "";
  return { identity, reloadKey };
}

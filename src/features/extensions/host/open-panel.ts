// Opening an extension's panel in the dock, from ⌘K, a command or the extension itself.
import type { JsonValue } from "@/lib/protocol";
import { openPanel } from "@/features/workspace/open";
import { useExtensions } from "../store";

export function openExtensionPanel(extensionId: string, panelId: string, params?: JsonValue): void {
  const panel = useExtensions.getState().contributions?.panels.find((p) => p.extensionId === extensionId && p.id === panelId);
  openPanel({ kind: "extension", extensionId, panelId, params, title: panel?.title }, { keep: true });
}

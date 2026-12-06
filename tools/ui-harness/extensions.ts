// The Extensions tab from fixtures: the bundled extensions as installed, answered from the Tauri
// stub, with the first one selected.
import type { ExtensionList, ExtensionSummary } from "@/lib/protocol";
import { useExtensions } from "@/features/extensions/store";
import { useExtensionsView } from "@/features/extensions/view";
import { responses } from "./tauri-stub";

const MANIFESTS = import.meta.glob<{ id: string; version: string; displayName: string; description: string; icon?: string; categories?: string[] }>(
  "../../src-tauri/resources/extensions/*/muon-extension.json",
  { eager: true, import: "default" },
);

const EXTENSIONS: ExtensionSummary[] = Object.values(MANIFESTS)
  .map((m) => ({
    id: m.id,
    version: m.version,
    displayName: m.displayName,
    description: m.description,
    icon: m.icon ?? null,
    categories: m.categories ?? [],
    source: { kind: "bundled" as const },
    status: "active" as const,
    enabledGlobally: true,
    projectOverride: null,
    problems: [],
    runtimeProblems: [],
    update: null,
    reloadedAt: null,
    pendingPermissions: [],
    contributes: [],
    guardOff: null,
  }))
  .sort((a, b) => a.displayName.localeCompare(b.displayName));

/** Fills the Extensions tab; `safeMode` shows the banner. */
export function stubExtensions(safeMode: boolean): void {
  const list: ExtensionList = { generation: 1, safeMode, extensions: EXTENSIONS, recommended: [] };
  responses.list_extensions = list;
  useExtensions.setState({ list });
  useExtensionsView.setState({ list: "installed", selected: { id: EXTENSIONS[0].id, source: null } });
}

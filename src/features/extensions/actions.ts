// What the user can do to installed extensions and marketplace sources. Failures end in a toast;
// successes need no refetch, since the engine's events bring the new state.
import { open } from "@tauri-apps/plugin-dialog";
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { ExtensionSummary } from "@/lib/protocol";
import { installExtension } from "./install";
import { plural } from "./model";
import { errorMessage, refreshExtensions, refreshSources, useExtensions } from "./store";
import { openExtensions } from "./view";

async function attempt(failure: string, run: () => Promise<unknown>): Promise<boolean> {
  try {
    await run();
    return true;
  } catch (err) {
    toast.error(failure, { description: errorMessage(err) });
    return false;
  }
}

/** Globally, or for the current project only. */
export async function setEnabled(extension: ExtensionSummary, enabled: boolean, forProject: boolean): Promise<void> {
  const projectId = forProject ? useExtensions.getState().projectId : null;
  const verb = enabled ? "enable" : "disable";
  if (await attempt(`Couldn't ${verb} ${extension.displayName}`, () => api.extensionSetEnabled(extension.id, enabled, projectId))) {
    await refreshExtensions();
  }
}

export async function uninstall(extension: ExtensionSummary): Promise<void> {
  if (await attempt(`Couldn't uninstall ${extension.displayName}`, () => api.extensionUninstall(extension.id))) {
    await refreshExtensions();
    toast(`Uninstalled ${extension.displayName}`);
  }
}

export async function setSafeMode(on: boolean): Promise<void> {
  if (await attempt(on ? "Couldn't turn on safe mode" : "Couldn't leave safe mode", () => api.extensionSetSafeMode(on))) {
    await refreshExtensions();
  }
}

/** Reloads one development extension, or all of them. */
export async function reloadDev(id: string | null = null): Promise<void> {
  await attempt("Couldn't reload", () => api.extensionReload(id));
}

export async function checkForUpdates(): Promise<void> {
  try {
    const updates = await api.extensionCheckUpdates();
    await refreshExtensions();
    if (updates.length === 0) toast("Everything is up to date");
    else toast(`${plural(updates.length, "update")} available`, { action: { label: "Show", onClick: () => openExtensions({ list: "updates" }) } });
  } catch (err) {
    toast.error("Couldn't check for updates", { description: errorMessage(err) });
  }
}

/** Copies a Muon extension or Claude Code plugin folder in, after the usual consent. */
export async function installFromFolder(): Promise<void> {
  const path = await open({ directory: true, multiple: false, title: "Install an extension folder" });
  if (typeof path === "string") await installExtension({ kind: "folder", path });
}

export async function installFromFile(): Promise<void> {
  const path = await open({ multiple: false, title: "Install an extension package", filters: [{ name: "Extension", extensions: ["tgz"] }] });
  if (typeof path === "string") await installExtension({ kind: "file", path });
}

/** Links a folder as a development extension, reloaded whenever it changes. */
export async function linkDevFolder(): Promise<void> {
  const path = await open({ directory: true, multiple: false, title: "Link a development extension" });
  if (typeof path !== "string") return;
  try {
    const linked = await api.extensionAddDev(path);
    await refreshExtensions();
    openExtensions({ list: "installed", select: { id: linked.id, source: null } });
  } catch (err) {
    toast.error(`Couldn't link ${path}`, { description: errorMessage(err) });
  }
}

export async function applyPreset(extensionId: string, presetId: string, title: string): Promise<void> {
  const { projectId } = useExtensions.getState();
  if (!projectId) {
    toast("Open a project to apply a preset");
    return;
  }
  if (await attempt(`Couldn't apply ${title}`, () => api.extensionApplyPreset(extensionId, presetId, projectId))) toast.success(`Applied ${title}`);
}

// ---- Marketplace sources ------------------------------------------------------------------------

export async function setSourceEnabled(id: string, enabled: boolean): Promise<void> {
  if (await attempt(enabled ? "Couldn't enable the source" : "Couldn't disable the source", () => api.setMarketplaceEnabled(id, enabled))) {
    await refreshSources();
  }
}

export async function removeSource(id: string): Promise<void> {
  if (await attempt("Couldn't remove the source", () => api.removeMarketplace(id))) await refreshSources();
}

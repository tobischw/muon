// Folders dropped on Muon's Dock icon open as projects. The app keeps them until they're taken,
// so a drop that started Muon is waiting when the window loads; the event covers a window that's
// already up. Opening a folder that's already a project just brings its tab forward.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { toast } from "sonner";
import { api, onOpenedFolders } from "@/lib/api";
import { useWorkspace } from "@/store/workspace";

async function openTakenFolders(): Promise<void> {
  for (const path of await api.takeOpenedFolders()) {
    try {
      await useWorkspace.getState().addProject(path);
    } catch (err) {
      toast.error(`Couldn't open ${path}`, { description: String(err) });
    }
  }
}

/** Opens folders dropped on the Dock icon from now on, and any that started Muon. */
export async function followOpenedFolders(): Promise<UnlistenFn> {
  const unlisten = await onOpenedFolders(() => void openTakenFolders());
  await openTakenFolders();
  return unlisten;
}

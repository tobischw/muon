import { open } from "@tauri-apps/plugin-dialog";
import { toast } from "sonner";
import { useWorkspace } from "@/store/workspace";

/** Shows the folder picker and opens the chosen folder as a project. */
export async function openFolder(): Promise<void> {
  const path = await open({ directory: true, multiple: false, title: "Open a project folder" });
  if (typeof path !== "string") return;
  try {
    await useWorkspace.getState().addProject(path);
  } catch (err) {
    toast.error(`Couldn't open ${path}`, { description: String(err) });
  }
}

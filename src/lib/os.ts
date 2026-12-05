// Clipboard and Finder, with failures surfaced as toasts.
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { toast } from "sonner";

export function copyText(text: string): void {
  navigator.clipboard.writeText(text).catch((err: unknown) => toast.error("Couldn't copy", { description: String(err) }));
}

export function revealInFinder(path: string): void {
  revealItemInDir(path).catch((err: unknown) => toast.error("Couldn't reveal in Finder", { description: String(err) }));
}

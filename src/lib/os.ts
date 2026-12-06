// Clipboard, Finder and the system browser, with failures surfaced as toasts.
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { toast } from "sonner";

export function copyText(text: string): void {
  navigator.clipboard.writeText(text).catch((err: unknown) => toast.error("Couldn't copy", { description: String(err) }));
}

export function revealInFinder(path: string): void {
  revealItemInDir(path).catch((err: unknown) => toast.error("Couldn't reveal in Finder", { description: String(err) }));
}

/** Opens a URL with the system: web pages in the default browser, mailto: in Mail, and so on. */
export function openExternal(url: string): void {
  openUrl(url).catch((err: unknown) => toast.error("Couldn't open the link", { description: String(err) }));
}

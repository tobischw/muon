import { cn } from "@/lib/utils";
import { iconSource } from "./icons";

/** An extension's icon, always in grayscale so the list stays black and white. */
export function ExtensionIcon({ icon, className }: { icon: string | null; className?: string }) {
  const source = iconSource(icon);
  if (source.kind === "image") {
    return <img src={source.url} alt="" draggable={false} className={cn("size-5 shrink-0 rounded-sm object-contain grayscale", className)} />;
  }
  const Icon = source.icon;
  return <Icon aria-hidden className={cn("size-5 shrink-0 text-muted-foreground", className)} />;
}

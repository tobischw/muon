import { iconSource } from "@/features/extensions/icons";
import { useExtensions } from "@/features/extensions/store";
import { cn } from "@/lib/utils";

/**
 * An extension panel's own icon (from its manifest), falling back to the extension's icon,
 * then the puzzle piece only when neither exists.
 */
export function ExtensionPanelIcon({ extensionId, panelId, className }: { extensionId: string; panelId: string; className?: string }) {
  const name = useExtensions((s) => {
    const panel = s.contributions?.panels.find((p) => p.extensionId === extensionId && p.id === panelId);
    return panel?.icon ?? s.list?.extensions.find((e) => e.id === extensionId)?.icon ?? null;
  });
  const icon = iconSource(name);
  if (icon.kind === "image") return <img src={icon.url} alt="" className={cn("size-3.5 shrink-0", className)} />;
  return <icon.icon className={className} />;
}

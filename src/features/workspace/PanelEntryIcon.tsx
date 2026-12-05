import { iconSource } from "@/features/extensions/icons";
import type { PanelEntry } from "./panel-entries";
import { PANEL_ICONS } from "./panel-icons";

/** A panel entry's (or activity bar view's) icon: Muon's for its own panels, the contributed one for an extension's. */
export function PanelEntryIcon({ entry, className }: { entry: Pick<PanelEntry, "spec" | "icon">; className?: string }) {
  if (entry.spec.kind !== "extension") {
    const Icon = PANEL_ICONS[entry.spec.kind];
    return <Icon className={className} />;
  }
  const icon = iconSource(entry.icon);
  if (icon.kind === "image") return <img src={icon.url} alt="" className={className ?? "size-4"} />;
  return <icon.icon className={className} />;
}

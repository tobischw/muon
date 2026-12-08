// Extension items as entries of Muon's context menus, from the contributions loaded now. Each menu
// builder adds `extensionMenuGroup(kind, target)` as one of its groups.
import type { MenuGroup } from "@/lib/menu";
import type { MenuKind, ProjectId } from "@/lib/protocol";
import { useRunners } from "@/features/runners/store";
import { viewerIn } from "@/features/multiplayer/for-you";
import { useAgents } from "@/store/agents-store";
import { iconSource } from "../icons";
import { useExtensions } from "../store";
import { runCommand } from "./commands";
import { menuEntries, type MenuTarget } from "./menus";

/** Whether someone shares the project with you, or you joined it: `project.shared`. */
export function isSharedProject(projectId: ProjectId): boolean {
  return viewerIn(projectId, useRunners.getState().list, useAgents.getState().shared) !== null;
}

export function extensionMenuGroup(menu: MenuKind, target: MenuTarget): MenuGroup {
  return menuEntries(useExtensions.getState().contributions, menu, target.context).map(({ item, command }) => {
    const icon = iconSource(item.icon);
    return {
      label: item.title,
      icon: icon.kind === "lucide" ? icon.icon : undefined,
      onSelect: () => void runCommand(command, target.run),
    };
  });
}

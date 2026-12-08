// Right-click menu of a top-level tab.
import { FolderOpen, Pin, PinOff, Repeat, SquareArrowOutUpRight } from "lucide-react";
import type { MenuGroup } from "@/lib/menu";
import { copyText, revealInFinder } from "@/lib/os";
import { useWorkspace } from "@/store/workspace";
import { openProjectOverview } from "@/features/project/actions";
import { projectSharingItems } from "@/features/multiplayer/menu";
import { popOutTab } from "@/features/popout/main-window";
import { openRecurringDialog } from "@/features/schedule/recurring-store";
import { canPopOut } from "@/features/popout/popouts";
import { resetLayout } from "./open";
import { isPinnedTab, useTabs, type TopTab } from "./tabs-store";

export function topTabMenu(tab: TopTab): MenuGroup[] {
  const { tabs, activeTabId, close, move, setPinned, activate } = useTabs.getState();
  const index = tabs.findIndex((t) => t.id === tab.id);
  // Bulk closes spare pinned tabs, as in a browser.
  const others = tabs.filter((t) => t.id !== tab.id && !isPinnedTab(t));
  const toTheRight = tabs.slice(index + 1).filter((t) => !isPinnedTab(t));
  // Tabs move only within their section, pinned or not.
  const section = tabs.filter((t) => isPinnedTab(t) === isPinnedTab(tab));
  const project = tab.kind === "project" ? useWorkspace.getState().projects.find((p) => p.id === tab.projectId) : undefined;
  return [
    [
      { label: "Close", shortcut: tab.id === activeTabId ? "⌘W" : undefined, onSelect: () => close(tab.id) },
      { label: "Close others", disabled: others.length === 0, onSelect: () => others.forEach((t) => close(t.id)) },
      { label: "Close to the right", disabled: toTheRight.length === 0, onSelect: () => toTheRight.forEach((t) => close(t.id)) },
    ],
    [
      tab.pinned
        ? { label: "Unpin tab", icon: PinOff, onSelect: () => setPinned(tab.id, false) }
        : { label: "Pin tab", icon: Pin, onSelect: () => setPinned(tab.id, true) },
    ],
    [
      { label: "Move left", disabled: section[0]?.id === tab.id, onSelect: () => move(tab.id, index - 1) },
      { label: "Move right", disabled: section.at(-1)?.id === tab.id, onSelect: () => move(tab.id, index + 1) },
      tab.kind === "detached" && canPopOut(tab.panel) && { label: "Open in new window", icon: SquareArrowOutUpRight, onSelect: () => popOutTab(tab.id) },
    ],
    [
      project && { label: "Project overview", onSelect: () => openProjectOverview(project.id) },
      project && { label: "New recurring schedule…", icon: Repeat, onSelect: () => openRecurringDialog({ kind: "new", projectId: project.id }) },
      project && {
        label: "Reset layout",
        onSelect: () => {
          activate(tab.id);
          resetLayout();
        },
      },
    ],
    project ? projectSharingItems(project.id) : [],
    // A project shared with you has no folder on this Mac.
    [!!project?.path && { label: "Copy path", onSelect: () => copyText(project.path) }],
    [!!project?.path && { label: "Reveal in Finder", icon: FolderOpen, onSelect: () => revealInFinder(project.path) }],
  ];
}

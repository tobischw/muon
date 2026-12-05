import { SquarePen } from "lucide-react";
import type { IDockviewHeaderActionsProps } from "dockview-react";
import { useFocus } from "@/store/focus";
import { useActiveParams } from "./group-active-params";
import { isMainKind, placePanelInGroup } from "./placement";

/**
 * Right after a group's tabs: starts a new thread in this group. Only groups of main content
 * show it, so the Threads and file tree sidebars don't grow a thread of their own.
 */
export function GroupNewThread({ containerApi, group }: IDockviewHeaderActionsProps) {
  const active = useActiveParams(group);
  if (active && !isMainKind(active.kind)) return null;
  const start = () => {
    placePanelInGroup(containerApi, { kind: "newThread" }, group);
    useFocus.getState().focusInput("composer");
  };
  return (
    <div className="flex h-full items-center px-1">
      <button
        type="button"
        aria-label="New thread"
        title="New thread (⌘N)"
        onClick={start}
        className="grid size-6 place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <SquarePen className="size-3.5" />
      </button>
    </div>
  );
}

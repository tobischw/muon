import { useState, type DragEvent } from "react";
import type { DockviewApi } from "dockview-react";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { startPanelDrag } from "../drag";
import { PanelEntryIcon } from "../PanelEntryIcon";
import { isShown, type SidebarState } from "./click";
import { useActivityOrder } from "./order-store";
import { clickView } from "./sidebar-group";
import { useSidebarState, useSidebarViews, useViewBadges } from "./use-sidebar";
import type { SidebarView, ViewBadge } from "./views";

/** Carries the dragged icon's view key, for reordering within the bar. */
const VIEW_DRAG = "application/x-muon-activity-view";

const BADGE_TONE: Record<ViewBadge["tone"], string> = {
  waiting: "bg-status-waiting",
  working: "bg-status-working",
  idle: "bg-status-idle",
};

/**
 * The strip of view icons at the left of a project's dock. Clicking one shows it in the sidebar
 * group (or focuses it where it was dragged), clicking the shown one hides the sidebar. Icons drag
 * to reorder, or onto the dock to put the view there.
 */
export function ActivityBar({ dock, projectId }: { dock: DockviewApi | null; projectId: ProjectId }) {
  const views = useSidebarViews();
  const state = useSidebarState(dock);
  const badges = useViewBadges(projectId);
  const move = useActivityOrder((s) => s.move);
  const [dragging, setDragging] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const keys = views.map((v) => v.key);

  const drop = (e: DragEvent, target: string) => {
    const moved = e.dataTransfer.getData(VIEW_DRAG);
    setOver(null);
    if (!moved) return;
    e.preventDefault();
    move(keys, moved, target);
  };

  return (
    <nav aria-label="Views" className="flex h-full w-12 shrink-0 flex-col items-center gap-2 border-r bg-background py-2.5">
      {views.map((view) => (
        <ViewButton
          key={view.key}
          view={view}
          state={state}
          badge={badges[view.key]}
          // A line on the side the icon would land: above when moving up, below when moving down.
          marker={over === view.key && dragging && dragging !== view.key ? (keys.indexOf(dragging) > keys.indexOf(view.key) ? "above" : "below") : null}
          onClick={() => dock && clickView(dock, view.spec)}
          onDragStart={(e) => {
            startPanelDrag(e, view.spec);
            e.dataTransfer.setData(VIEW_DRAG, view.key);
            setDragging(view.key);
          }}
          onDragEnd={() => {
            setDragging(null);
            setOver(null);
          }}
          onDragOver={(e) => {
            if (!e.dataTransfer.types.includes(VIEW_DRAG)) return;
            e.preventDefault();
            setOver(view.key);
          }}
          onDrop={(e) => drop(e, view.key)}
        />
      ))}
    </nav>
  );
}

interface ViewButtonProps {
  view: SidebarView;
  state: SidebarState;
  badge: ViewBadge | undefined;
  marker: "above" | "below" | null;
  onClick: () => void;
  onDragStart: (e: DragEvent) => void;
  onDragEnd: () => void;
  onDragOver: (e: DragEvent) => void;
  onDrop: (e: DragEvent) => void;
}

function ViewButton({ view, state, badge, marker, ...handlers }: ViewButtonProps) {
  const shown = isShown(state, view.key);
  const inSidebar = state.places[view.key] === "sidebar";
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label={badge ? `${view.title}, ${badge.label}` : view.title}
          aria-pressed={shown}
          draggable
          {...handlers}
          className={cn(
            // A small square that hugs the icon, well rounded.
            "relative grid size-8 place-items-center rounded-[10px] transition-colors hover:bg-accent/60 hover:text-foreground",
            shown ? "bg-accent text-foreground" : inSidebar ? "text-foreground/80" : "text-muted-foreground",
          )}
        >
          <PanelEntryIcon entry={view} className="size-[18px]" />
          {badge && (
            <span
              aria-hidden
              className={cn(
                "absolute -right-1.5 -bottom-1 grid h-4 min-w-4 place-items-center rounded-full px-1 text-[10px] leading-none font-medium text-background tabular-nums ring-2 ring-background",
                BADGE_TONE[badge.tone],
              )}
            >
              {badge.count > 99 ? "99+" : badge.count}
            </span>
          )}
          {marker && <span aria-hidden className={cn("absolute inset-x-1 h-0.5 rounded-full bg-foreground", marker === "above" ? "-top-1" : "-bottom-1")} />}
        </button>
      </TooltipTrigger>
      <TooltipContent side="right" sideOffset={6}>
        {view.title}
        {view.shortcut && <span className="ml-2 opacity-60">{view.shortcut}</span>}
      </TooltipContent>
    </Tooltip>
  );
}

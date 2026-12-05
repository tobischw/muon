import { Puzzle, Settings } from "lucide-react";
import { useState, type DragEvent } from "react";
import type { DockviewApi } from "dockview-react";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "@/components/ui/tooltip";
import type { ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { openExtensions } from "@/features/extensions/view";
import { openPreferences } from "@/features/preferences/host";
import { useAgents } from "@/store/agents-store";
import { startPanelDrag } from "../drag";
import { PanelLead } from "../PanelLead";
import { useTabs } from "../tabs-store";
import { inSidebar, isShown, type SidebarState } from "./click";
import { useActivityOrder } from "./order-store";
import { PAGE_BUTTONS, type PageButton } from "./page-buttons";
import { clickView } from "./sidebar-group";
import { useBarItems, useSidebarState, useViewBadges } from "./use-sidebar";
import type { BarItem, ViewBadge } from "./views";

/** Carries the dragged icon's key, for reordering within the bar. */
const VIEW_DRAG = "application/x-muon-activity-view";

/** Every icon of the bar: a small square that hugs the icon, well rounded. */
const BAR_BUTTON = "relative grid size-8 place-items-center rounded-[10px] transition-colors hover:bg-background/70 hover:text-foreground";
/** Active, it sits on a small card like the sidebar it shows. */
const ACTIVE = "bg-background text-foreground ring-1 ring-border";

const PAGE_ICONS = { extensions: Puzzle, settings: Settings } as const;
const OPEN_PAGE = { extensions: () => openExtensions(), settings: openPreferences } as const;

const BADGE_TONE: Record<ViewBadge["tone"], string> = {
  waiting: "bg-status-waiting",
  working: "bg-status-working",
  idle: "bg-status-idle",
};

/**
 * The strip of icons at the left of a project's dock: one per panel in the sidebar group, plus the
 * default views that aren't open anywhere. Clicking one shows it in the sidebar, clicking the
 * shown one hides the sidebar. Icons drag to reorder, or onto the dock to move the panel there,
 * which takes its icon off the bar. Extensions and Settings sit fixed at the foot.
 */
export function ActivityBar({ dock, projectId }: { dock: DockviewApi | null; projectId: ProjectId }) {
  const state = useSidebarState(dock);
  const views = useBarItems(state);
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
    // Its own provider, so the bar works wherever a dock is mounted.
    <TooltipProvider>
      <nav aria-label="Views" className="flex h-full w-14 shrink-0 flex-col items-center gap-2.5 py-2.5">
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
        <div className="mt-auto flex flex-col items-center gap-2">
          {PAGE_BUTTONS.map((button) => (
            <PageButtonView key={button.tabId} button={button} />
          ))}
        </div>
      </nav>
    </TooltipProvider>
  );
}

interface ViewButtonProps {
  view: BarItem;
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
  const docked = inSidebar(state, view.key);
  // Agent tabs follow renames; their dock title is the one they opened with.
  const title = useAgents((s) => (view.spec.kind === "agent" ? s.agents[view.spec.agentId]?.info.title : undefined)) ?? view.title;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label={badge ? `${title}, ${badge.label}` : title}
          aria-pressed={shown}
          draggable
          {...handlers}
          className={cn(BAR_BUTTON, shown ? ACTIVE : docked ? "text-foreground/80" : "text-muted-foreground")}
        >
          <PanelLead spec={view.spec} className="size-[18px]" />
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
        {title}
        {view.shortcut && <span className="ml-2 opacity-60">{view.shortcut}</span>}
      </TooltipContent>
    </Tooltip>
  );
}

/** Opens the Extensions or Settings page; fixed in place, never dragged. */
function PageButtonView({ button }: { button: PageButton }) {
  const active = useTabs((s) => s.activeTabId === button.tabId);
  const Icon = PAGE_ICONS[button.tabId];
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label={button.title}
          aria-pressed={active}
          onClick={OPEN_PAGE[button.tabId]}
          className={cn(BAR_BUTTON, active ? ACTIVE : "text-muted-foreground")}
        >
          <Icon className="size-[18px]" />
        </button>
      </TooltipTrigger>
      <TooltipContent side="right" sideOffset={6}>
        {button.title}
        <span className="ml-2 opacity-60">{button.shortcut}</span>
      </TooltipContent>
    </Tooltip>
  );
}

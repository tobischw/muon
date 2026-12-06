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
import { panelKey } from "../panels";
import { carriesPanel, clickView, droppedPanel, showView } from "./sidebar-group";
import { useBarItems, useSidebarState, useViewBadges } from "./use-sidebar";
import type { BarItem, ViewBadge } from "./views";

/** Carries the dragged icon's key, for reordering within the bar. */
const VIEW_DRAG = "application/x-muon-activity-view";
/** A drop past the last icon. */
const END = "";

/**
 * The line on the side a drag over `key` would land. Reordering: above when moving up, below when
 * moving down. A panel coming in: above, since it goes before the icon.
 */
function markerFor(key: string, over: string | null, dragging: string | null, keys: readonly string[]): "above" | "below" | null {
  if (over !== key || dragging === key) return null;
  if (dragging === null) return "above";
  return keys.indexOf(dragging) > keys.indexOf(key) ? "above" : "below";
}

/** Every icon of the bar: a small square that hugs the icon, well rounded. */
const BAR_BUTTON = "relative grid size-8 place-items-center rounded-[10px] transition-colors hover:bg-background/70 hover:text-foreground";
/** Active, it sits on a small card like the sidebar it shows. */
const ACTIVE = "bg-background text-foreground ring-1 ring-border";

const PAGE_ICONS = { extensions: Puzzle, settings: Settings } as const;
const OPEN_PAGE = { extensions: () => openExtensions(), settings: openPreferences } as const;

const BADGE_TONE: Record<ViewBadge["tone"], string> = {
  waiting: "bg-status-waiting",
  working: "bg-status-working",
  done: "bg-status-done",
  idle: "bg-status-idle",
};

/**
 * The strip of icons at the left of a project's dock: one per panel in the sidebar group, plus the
 * default views that aren't open anywhere. Clicking one shows it in the sidebar, clicking the
 * shown one hides the sidebar. Icons drag to reorder, or onto the dock to move the panel there,
 * which takes its icon off the bar; a panel or tree item dropped on the bar moves into the sidebar,
 * its icon where it was dropped. Extensions and Settings sit fixed at the foot.
 */
export function ActivityBar({ dock, projectId }: { dock: DockviewApi | null; projectId: ProjectId }) {
  const state = useSidebarState(dock);
  const views = useBarItems(state);
  const badges = useViewBadges(projectId);
  const { move, place } = useActivityOrder();
  /** The bar's own icon being dragged, to reorder. */
  const [dragging, setDragging] = useState<string | null>(null);
  /** Where a drag would land: before this icon, or (END) after the last. */
  const [over, setOver] = useState<string | null>(null);
  const keys = views.map((v) => v.key);
  const incoming = (e: DragEvent) => !e.dataTransfer.types.includes(VIEW_DRAG) && carriesPanel(e.dataTransfer);

  const dragOver = (e: DragEvent, target: string) => {
    if (!e.dataTransfer.types.includes(VIEW_DRAG) && !incoming(e)) return;
    e.preventDefault();
    e.stopPropagation();
    setOver(target);
  };

  const drop = (e: DragEvent, target: string) => {
    setOver(null);
    const moved = e.dataTransfer.getData(VIEW_DRAG);
    if (moved) {
      e.preventDefault();
      e.stopPropagation();
      if (target !== END) move(keys, moved, target);
      return;
    }
    const spec = dock && droppedPanel(dock, e.dataTransfer);
    if (!dock || !spec) return;
    e.preventDefault();
    e.stopPropagation();
    showView(dock, spec);
    place(keys, panelKey(spec), target === END ? null : target);
  };

  return (
    // Its own provider, so the bar works wherever a dock is mounted.
    <TooltipProvider>
      <nav
        aria-label="Views"
        onDragOver={(e) => dragOver(e, END)}
        onDragLeave={(e) => {
          if (!(e.relatedTarget instanceof Node && e.currentTarget.contains(e.relatedTarget))) setOver(null);
        }}
        onDrop={(e) => drop(e, END)}
        className="flex h-full w-14 shrink-0 flex-col items-center gap-2.5 py-2.5"
      >
        {views.map((view) => (
          <ViewButton
            key={view.key}
            view={view}
            state={state}
            badge={badges[view.key]}
            marker={markerFor(view.key, over, dragging, keys)}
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
            onDragOver={(e) => dragOver(e, view.key)}
            onDrop={(e) => drop(e, view.key)}
          />
        ))}
        {over === END && dragging === null && <span aria-hidden className="h-0.5 w-6 shrink-0 rounded-full bg-foreground" />}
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

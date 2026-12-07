import { getPanelData } from "dockview-react";
import { Check, Pin, Plus, Puzzle, Settings, X } from "lucide-react";
import { useEffect, useRef, useState, type DragEvent, type ReactNode } from "react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { ComputerLabel } from "@/features/multiplayer/ComputerLabel";
import { SharedMark } from "@/features/multiplayer/Here";
import { requestsLabel } from "@/features/multiplayer/join-requests";
import { useRequestCount } from "@/features/multiplayer/use-join-requests";
import { useViewer } from "@/features/multiplayer/use-people";
import { agentsWaitingOnYou } from "@/features/agents/needs-you";
import { selectBuildingLabel } from "@/features/project/context-agents";
import { selectRunningCount } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useNow } from "@/hooks/use-now";
import { useWorkspace } from "@/store/workspace";
import { cn } from "@/lib/utils";
import { hasPanelDrag, readPanelDrag } from "./drag";
import { detachDockPanel, detachSpec } from "./open";
import { ExtensionPanelIcon } from "./ExtensionPanelIcon";
import { PANEL_ICONS } from "./panel-icons";
import { revealTab } from "./reveal-tab";
import { justFinished } from "./tab-badges";
import { projectOf, useTabs, type TopTab } from "./tabs-store";
import { TabButton } from "./TabButton";
import { topTabMenu } from "./top-tab-menu";

const TAB_DRAG = "application/x-muon-top-tab";
// The active tab is already bg-accent, so the button lightens instead.
const BUTTON_HOVER = "hover:bg-background/60";

/**
 * One tab per project plus detached workspaces. Drag tabs to reorder; drop a dock
 * tab or a tree item here to give it a top-level tab of its own.
 */
export function TopTabs() {
  const tabs = useTabs((s) => s.tabs);
  const move = useTabs((s) => s.move);
  const [dropIndex, setDropIndex] = useState<number | null>(null);
  const [panelOver, setPanelOver] = useState(false);

  const acceptsPanel = (e: DragEvent) => Boolean(getPanelData()) || hasPanelDrag(e.dataTransfer);

  const onStripDragOver = (e: DragEvent) => {
    if (!acceptsPanel(e)) return;
    e.preventDefault();
    setPanelOver(true);
  };

  const onStripDrop = (e: DragEvent) => {
    setPanelOver(false);
    const dockPanel = getPanelData();
    if (dockPanel?.panelId) detachDockPanel(dockPanel.panelId);
    else {
      const spec = readPanelDrag(e.dataTransfer);
      if (spec) detachSpec(spec);
    }
  };

  return (
    <div
      data-tauri-drag-region
      onDragOver={onStripDragOver}
      onDragLeave={(e) => {
        // Moving between tabs fires this too; only leaving the strip clears what it shows.
        if (e.relatedTarget instanceof Node && e.currentTarget.contains(e.relatedTarget)) return;
        setPanelOver(false);
        setDropIndex(null);
      }}
      onDrop={onStripDrop}
      // Inset, so the strip's scrolling doesn't clip it.
      className={cn(
        "scrollbar-none flex min-w-0 items-center gap-0.5 overflow-x-auto rounded-md",
        panelOver && "outline-1 -outline-offset-1 outline-ring/70 outline-dashed",
      )}
    >
      {tabs.map((tab, index) => (
        <TopTabItem
          key={tab.id}
          tab={tab}
          dropTarget={dropIndex === index}
          onDragOver={(e) => {
            if (!e.dataTransfer.types.includes(TAB_DRAG)) return;
            e.preventDefault();
            e.stopPropagation();
            setDropIndex(index);
          }}
          onDrop={(e) => {
            const id = e.dataTransfer.getData(TAB_DRAG);
            if (!id) return;
            e.stopPropagation();
            move(id, index);
            setDropIndex(null);
          }}
          onDragEnd={() => setDropIndex(null)}
        />
      ))}
      {/* The start page: build something new, or open a recent project or folder from there. */}
      <button
        type="button"
        aria-label="New"
        title="New project or folder"
        onClick={() => useTabs.getState().showStart()}
        className="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <Plus className="size-4" />
      </button>
    </div>
  );
}

interface TopTabItemProps {
  tab: TopTab;
  /** A dragged tab would land here: a bar marks the spot, before this tab. */
  dropTarget: boolean;
  onDragOver: (e: DragEvent) => void;
  onDrop: (e: DragEvent) => void;
  onDragEnd: () => void;
}

function TopTabItem({ tab, dropTarget, onDragOver, onDrop, onDragEnd }: TopTabItemProps) {
  const active = useTabs((s) => s.activeTabId === tab.id);
  const activate = useTabs((s) => s.activate);
  const close = useTabs((s) => s.close);
  const setPinned = useTabs((s) => s.setPinned);
  const title = useTabTitle(tab);
  const ref = useRef<HTMLDivElement>(null);

  // A tab that becomes active, including one just opened at the end, scrolls into view.
  useEffect(() => {
    if (active && ref.current) revealTab(ref.current);
  }, [active]);

  return (
    <ContextMenuFor items={() => topTabMenu(tab)}>
      <div
        ref={ref}
        role="tab"
        aria-selected={active}
        draggable
        onDragStart={(e) => e.dataTransfer.setData(TAB_DRAG, tab.id)}
        onDragOver={onDragOver}
        onDrop={onDrop}
        onDragEnd={onDragEnd}
        onClick={() => activate(tab.id)}
        onAuxClick={(e) => e.button === 1 && !tab.pinned && close(tab.id)}
        className={cn(
          "group relative flex h-7 max-w-56 shrink-0 cursor-default items-center gap-2 rounded-md pr-1 pl-2.5 text-sm",
          active
            ? "bg-accent text-foreground"
            : "text-muted-foreground hover:bg-accent/50 hover:text-foreground data-[state=open]:bg-accent/50",
        )}
      >
        {/* Where a dragged tab would land: a thin bar in the gap before this one. */}
        {dropTarget && <span aria-hidden className="pointer-events-none absolute inset-y-1 -left-px w-0.5 rounded-full bg-foreground" />}
        <TabIcon tab={tab} />
        <span className="truncate font-medium">{title}</span>
        {tab.kind === "project" && <SharedMark projectId={tab.projectId} />}
        {tab.kind === "project" && <ComputerLabel projectId={tab.projectId} glyph={false} showMine={false} className="text-xs" />}
        {tab.kind === "project" && <RunningCount projectId={tab.projectId} />}
        {tab.pinned ? (
          <TabButton label={`Unpin ${title}`} title="Unpin" onClick={() => setPinned(tab.id, false)} className={cn(BUTTON_HOVER, "opacity-60")}>
            <Pin className="size-3 fill-current" />
          </TabButton>
        ) : (
          <TabButton label={`Close ${title}`} onClick={() => close(tab.id)} className={cn(BUTTON_HOVER, active ? "opacity-60" : "opacity-0 group-hover:opacity-60")}>
            <X className="size-3" />
          </TabButton>
        )}
      </div>
    </ContextMenuFor>
  );
}

function useTabTitle(tab: TopTab): string {
  const projectName = useWorkspace((s) => s.projects.find((p) => p.id === projectOf(tab))?.name);
  const agentTitle = useAgents((s) =>
    tab.kind === "detached" && tab.panel.kind === "agent" ? s.agents[tab.panel.agentId]?.info.title : undefined,
  );
  switch (tab.kind) {
    case "project":
      return projectName ?? "Project";
    case "settings":
      return "Settings";
    case "extensions":
      return "Extensions";
    case "detached":
      return agentTitle ?? tab.title;
  }
}

function TabIcon({ tab }: { tab: TopTab }) {
  switch (tab.kind) {
    case "project":
      return <ProjectBadges projectId={tab.projectId} />;
    case "settings":
      return <Settings className="size-3.5 shrink-0" />;
    case "extensions":
      return <Puzzle className="size-3.5 shrink-0" />;
    case "detached":
      return <DetachedIcon tab={tab} />;
  }
}

function ProjectBadges({ projectId }: { projectId: string }): ReactNode {
  const viewer = useViewer(projectId);
  const waiting = useAgents((s) => agentsWaitingOnYou(s, projectId, viewer).length > 0);
  const joining = useRequestCount(projectId);
  const buildingContext = useAgents((s) => selectBuildingLabel(s, projectId));
  if (waiting || joining > 0) {
    const label = [waiting && "Needs you", joining > 0 && requestsLabel(joining)].filter(Boolean).join(" · ");
    return <span role="img" aria-label={label} title={label} className="size-1.5 shrink-0 rounded-full bg-status-waiting" />;
  }
  if (buildingContext) {
    return (
      <span
        role="img"
        aria-label={buildingContext}
        title={buildingContext}
        className="size-3 shrink-0 animate-[spin_1.6s_linear_infinite] rounded-full border-[1.5px] border-current border-t-transparent opacity-60 motion-reduce:animate-none"
      />
    );
  }
  return null;
}

/**
 * Running and just-finished counts as one split pill: side by side, a hairline apart, the inner
 * corners squared, so they read as one thing about the project.
 */
function RunningCount({ projectId }: { projectId: string }) {
  const running = useAgents((s) => selectRunningCount(s, projectId));
  const now = useNow(true, 30_000);
  const finished = useAgents((s) => justFinished(s, projectId, now));
  if (running === 0 && finished === 0) return null;
  const both = running > 0 && finished > 0;
  return (
    <span className="inline-flex shrink-0 items-center gap-px">
      {running > 0 && <RunningBadge running={running} className={both ? "rounded-l-full rounded-r-[3px]" : "rounded-full"} />}
      {finished > 0 && <FinishedBadge finished={finished} className={both ? "rounded-l-[3px] rounded-r-full" : "rounded-full"} />}
    </span>
  );
}

const BADGE = "inline-flex shrink-0 items-center gap-1 px-1.5 text-[11px] tabular-nums";

/** Threads that finished in the last few minutes, in the done color: worth a look. */
function FinishedBadge({ finished, className }: { finished: number; className: string }) {
  return (
    <span title={`${finished} just finished`} className={cn(BADGE, "bg-status-done/15 text-status-done", className)}>
      <Check aria-hidden className="size-3" />
      {finished}
    </span>
  );
}

function RunningBadge({ running, className }: { running: number; className: string }) {
  return (
    <span title={`${running} running`} className={cn(BADGE, "bg-status-working/15 text-status-working", className)}>
      <span aria-hidden className="size-1.5 rounded-full bg-current animate-pulse-dot" />
      {running}
    </span>
  );
}

function DetachedIcon({ tab }: { tab: Extract<TopTab, { kind: "detached" }> }) {
  if (tab.panel.kind === "extension") {
    return <ExtensionPanelIcon extensionId={tab.panel.extensionId} panelId={tab.panel.panelId} className="size-3.5 shrink-0" />;
  }
  const Icon = PANEL_ICONS[tab.panel.kind];
  return <Icon className="size-3.5 shrink-0" />;
}

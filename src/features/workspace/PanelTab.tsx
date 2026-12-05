import { Pin, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { IDockviewPanelHeaderProps } from "dockview-react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { ARTIFACT_HINT } from "@/features/artifacts";
import { FadingTitle } from "@/features/agents/FadingTitle";
import { isRunning } from "@/features/agents/status";
import { useAgents } from "@/store/agents-store";
import { cn } from "@/lib/utils";
import { PanelLead } from "./PanelLead";
import { panelTabMenu } from "./panel-tab-menu";
import { isPanelParams } from "./panels";
import { setTabPinned } from "./pinned-tabs";
import { revealTab } from "./reveal-tab";
import { TabButton } from "./TabButton";

const BUTTON_HOVER = "hover:bg-accent hover:!opacity-100";

/**
 * Every dock tab: kind icon (or agent color + status) and title. Preview tabs are italic;
 * double-click keeps them. Pinned tabs show a pin, which unpins, where others show ✕.
 */
export function PanelTab({ api, params }: IDockviewPanelHeaderProps) {
  const title = useTitle(api);
  const ref = useRevealWhenOpened(api);
  if (!isPanelParams(params)) return null;

  return (
    <ContextMenuFor items={() => panelTabMenu(api, params)}>
      <div
        ref={ref}
        onDoubleClick={() => params.preview && api.updateParameters({ ...params, preview: false })}
        onAuxClick={(e) => e.button === 1 && !params.pinned && api.close()}
        // dockview's own tab padding is zeroed in dock-theme.css; pl-5 keeps the old 20px lead.
        className="group relative flex h-full items-center gap-2 pr-1 pl-5 text-[13px]"
      >
        <PanelLead spec={params} className="size-3.5 text-muted-foreground" />
        <span
          title={params.kind === "artifact" ? ARTIFACT_HINT : undefined}
          className={cn(
            "max-w-48 truncate",
            params.preview && "italic",
            // Artifacts are ephemeral: dashed where other tabs are solid.
            params.kind === "artifact" && "underline decoration-muted-foreground/50 decoration-dashed underline-offset-4",
          )}
        >
          {params.kind === "agent" ? <AgentTitle agentId={params.agentId} fallback={title} /> : title}
        </span>
        {params.pinned ? (
          <TabButton label={`Unpin ${title}`} title="Unpin" onClick={() => setTabPinned(api, params, false)} className={cn(BUTTON_HOVER, "opacity-60")}>
            <Pin className="size-3 fill-current" />
          </TabButton>
        ) : (
          <TabButton
            label={`Close ${title}`}
            onClick={() => api.close()}
            className={cn(BUTTON_HOVER, "opacity-0 group-hover:opacity-70 [.dv-active-tab_&]:opacity-60")}
          >
            <X className="size-3" />
          </TabButton>
        )}
        {params.kind === "agent" && <AgentTabBar agentId={params.agentId} />}
      </div>
    </ContextMenuFor>
  );
}

function AgentTitle({ agentId, fallback }: { agentId: string; fallback: string }) {
  return <FadingTitle title={useAgents((s) => s.agents[agentId]?.info.title) ?? fallback} />;
}

/** A hairline sweep on running tabs. It is the only running bar, so the thread view has none. */
function AgentTabBar({ agentId }: { agentId: string }) {
  const running = useAgents((s) => {
    const agent = s.agents[agentId];
    return agent ? isRunning(agent.status) : false;
  });
  if (!running) return null;
  return (
    <span
      aria-hidden
      className="activity-bar pointer-events-none absolute inset-x-0 bottom-0 h-px"
    />
  );
}

/**
 * dockview scrolls a new active tab into view before React renders its content. At that
 * moment the tab has no width, so it ends up just past the edge of a full strip. This
 * scrolls the strip again once the tab has its real size.
 */
function useRevealWhenOpened(api: IDockviewPanelHeaderProps["api"]) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const tab = ref.current?.closest<HTMLElement>(".dv-tab");
    if (tab && api.isVisible) revealTab(tab);
  }, [api]);
  return ref;
}

function useTitle(api: IDockviewPanelHeaderProps["api"]): string {
  const [title, setTitle] = useState(api.title ?? "");
  useEffect(() => {
    const sub = api.onDidTitleChange((e) => setTitle(e.title));
    return () => sub.dispose();
  }, [api]);
  return title;
}

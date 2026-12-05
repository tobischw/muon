import { Pin, X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { IDockviewPanelHeaderProps } from "dockview-react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { ARTIFACT_HINT, artifactIcon, artifactKind } from "@/features/artifacts";
import { FadingTitle } from "@/features/agents/FadingTitle";
import { agentColor, isRunning } from "@/features/agents/status";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { selectIsFocusFile } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { cn } from "@/lib/utils";
import { ExtensionPanelIcon } from "./ExtensionPanelIcon";
import { PANEL_ICONS } from "./panel-icons";
import { panelTabMenu } from "./panel-tab-menu";
import { isPanelParams, type PanelParams } from "./panels";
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
        <TabLead params={params} />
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

function TabLead({ params }: { params: PanelParams }): ReactNode {
  if (params.kind === "agent") return <AgentLead agentId={params.agentId} />;
  if (params.kind === "file") return <FileLead agentId={params.agentId} path={params.path} />;
  if (params.kind === "extension") {
    return <ExtensionPanelIcon extensionId={params.extensionId} panelId={params.panelId} className="size-3.5 shrink-0 text-muted-foreground" />;
  }
  const Icon = params.kind === "artifact" ? artifactIcon(artifactKind(params.path)) : PANEL_ICONS[params.kind];
  return <Icon className="size-3.5 shrink-0 text-muted-foreground" />;
}

function AgentLead({ agentId }: { agentId: string }) {
  const agent = useAgents((s) => s.agents[agentId]);
  if (!agent) return null;
  return (
    <StatusGlyph status={agent.status} className="size-3" />
  );
}

/** A file's icon, marked in its thread's color while a conversation is about it. */
function FileLead({ agentId, path }: { agentId: string; path: string }) {
  const color = useAgents((s) => {
    const threadId = s.agents[agentId]?.info.rootId ?? agentId;
    return selectIsFocusFile(s, threadId, path) ? (s.agents[threadId]?.info.color ?? null) : null;
  });
  const Icon = PANEL_ICONS.file;
  return (
    <span className="relative shrink-0">
      <Icon className="size-3.5 text-muted-foreground" />
      {color !== null && (
        <span
          aria-label="In a conversation"
          className="absolute -right-0.5 -bottom-0.5 size-1.5 rounded-full ring-1 ring-background"
          style={{ background: agentColor(color) }}
        />
      )}
    </span>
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

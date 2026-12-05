import { BookOpen, ChevronRight, GitFork, Pin } from "lucide-react";
import type { AgentState } from "@/store/agents";
import { fadeUp, isFresh } from "@/lib/motion";
import { cn } from "@/lib/utils";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { RelativeTime } from "@/features/artifacts/RelativeTime";
import { contextLine, contextProgress } from "@/features/project/context-progress";
import { openAgent } from "@/features/workspace/open";
import { useSelectedAgentId } from "@/features/workspace/tabs-store";
import { DoneSince } from "./DoneSince";
import { RoutedModel } from "@/features/providers";
import { TaskProgress } from "@/features/tasks/TaskProgress";
import { Elapsed } from "./Elapsed";
import { StatusGlyph } from "./StatusGlyph";
import { activityLine } from "./activity";
import { agentMenu } from "./agent-menu";
import { endFolderDrag, startAgentDrag } from "./folder-drag";
import { FadingTitle } from "./FadingTitle";
import { RenameField } from "./RenameField";
import { requestRename, useRenameRequest } from "./rename-thread";
import { isRunning } from "./status";

const ROW_BODY = "flex min-w-0 flex-1 items-start gap-2.5 py-1.5 pr-2 pl-2 text-left";

interface AgentRowProps {
  agent: AgentState;
  depth: number;
  /** Extra indentation, for threads inside folders; `depth` stays the agent's depth below its thread. */
  indent?: number;
  /** Shown only for rows that have children. */
  expanded?: boolean;
  onToggle?: () => void;
  /** Short matched text shown when a search query matched outside the title. */
  matchHint?: string | null;
  /** Project name shown when a search hit comes from another project. */
  projectLabel?: string | null;
}

/**
 * One agent in the sidebar: status, title, live activity and elapsed time (or when it moved to
 * Done). A just-spawned agent's row eases in.
 */
export function AgentRow({ agent, depth, indent = 0, expanded, onToggle, matchHint, projectLabel }: AgentRowProps) {
  const selected = useSelectedAgentId() === agent.info.id;
  const renaming = useRenameRequest((s) => s.agentId === agent.info.id);
  if (agent.info.kind === "context") return <ContextRow agent={agent} level={depth + indent} selected={selected} />;
  const needsYou = agent.status === "waiting";
  const running = !agent.archived && isRunning(agent.status);
  const titleSize = depth === 0 ? "text-[15px]" : "text-sm";
  // Threads and forks, not subagents: their titles come from their tasks.
  const renamable = agent.info.kind !== "subagent";

  const body = (
    <>
      <StatusGlyph status={agent.status} agentColor={agent.info.color} className="mt-[3px]" />
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-2">
          {agent.info.kind === "fork" && <GitFork className="size-3 shrink-0 text-muted-foreground" />}
          {renaming ? (
            <RenameField agentId={agent.info.id} title={agent.info.title} className={titleSize} />
          ) : (
            <FadingTitle
              title={agent.info.title}
              onDoubleClick={(e) => {
                if (!renamable) return;
                e.stopPropagation();
                requestRename(agent.info.id);
              }}
              className={cn("truncate", titleSize, needsYou && "font-semibold")}
            />
          )}
          {agent.pinned && <Pin aria-label="Pinned" className="size-3 shrink-0 fill-current text-muted-foreground" />}
        </span>
        <span
          className={cn(
            "mt-0.5 block w-fit max-w-full truncate text-xs",
            matchHint
              ? "text-muted-foreground"
              : agent.archived
                ? "text-muted-foreground"
                : needsYou
                  ? "text-foreground/80"
                  : agent.status === "failed"
                    ? "text-status-failed"
                    : running
                      ? "shimmer-text"
                      : "text-muted-foreground",
          )}
        >
          {matchHint ? matchHint : agent.archived ? <DoneSince agent={agent} /> : activityLine(agent)}
        </span>
      </span>
      {projectLabel ? (
        <span className="mt-0.5 max-w-24 shrink-0 truncate text-xs text-muted-foreground">{projectLabel}</span>
      ) : (
        !agent.archived && (
          <span className="mt-0.5 flex shrink-0 gap-2 text-xs text-muted-foreground">
            {agent.info.kind === "subagent" && <RoutedModel info={agent.info} />}
            <TaskProgress tasks={agent.tasks} />
            <Elapsed agent={agent} />
          </span>
        )
      )}
    </>
  );

  return (
    <ContextMenuFor items={() => agentMenu(agent)}>
      <div
        ref={isFresh(agent.startedAt) ? fadeUp : undefined}
        className={cn(
          "group relative flex items-start rounded-md transition-colors",
          selected ? "bg-accent" : "hover:bg-accent/60 data-[state=open]:bg-accent/60",
        )}
        style={{ paddingLeft: (depth + indent) * 18 }}
      >
        {depth + indent > 0 && <TreeConnector depth={depth + indent} />}
        {/* An input can't sit inside a button, so the row stops being one while it's renamed. */}
        {renaming ? (
          <div className={ROW_BODY}>{body}</div>
        ) : (
          <button
            type="button"
            onClick={() => openAgent(agent.info.id)}
            onDoubleClick={() => openAgent(agent.info.id, { keep: true })}
            draggable
            onDragStart={(e) => startAgentDrag(e, agent)}
            onDragEnd={endFolderDrag}
            className={ROW_BODY}
          >
            {body}
          </button>
        )}
        {onToggle && (
          <button
            type="button"
            aria-label={expanded ? "Collapse" : "Expand"}
            onClick={onToggle}
            className="mt-1.5 mr-1 grid size-5 place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
          >
            <ChevronRight className={cn("size-3.5 transition-transform", expanded && "rotate-90")} />
          </button>
        )}
      </div>
    </ContextMenuFor>
  );
}

/** The project-context agent: one muted line with its build phase, or when it last updated the document. */
function ContextRow({ agent, level, selected }: { agent: AgentState; level: number; selected: boolean }) {
  const needsYou = agent.status === "waiting";
  const failed = agent.status === "failed";
  const progress = contextProgress(agent);
  return (
    <ContextMenuFor items={() => agentMenu(agent)}>
      <div
        ref={isFresh(agent.startedAt) ? fadeUp : undefined}
        className={cn(
          "relative rounded-md transition-colors",
          selected ? "bg-accent" : "hover:bg-accent/60 data-[state=open]:bg-accent/60",
        )}
        style={{ paddingLeft: level * 18 }}
      >
        {level > 0 && <TreeConnector depth={level} />}
        <button
          type="button"
          onClick={() => openAgent(agent.info.id)}
          onDoubleClick={() => openAgent(agent.info.id, { keep: true })}
          draggable
          onDragStart={(e) => startAgentDrag(e, agent)}
          onDragEnd={endFolderDrag}
          className="flex w-full min-w-0 items-center gap-2 px-2 py-1 text-left text-xs text-muted-foreground hover:text-foreground"
        >
          <BookOpen className="size-3.5 shrink-0" />
          <span className="shrink-0">{agent.info.title}</span>
          {agent.pinned && <Pin aria-label="Pinned" className="size-3 shrink-0 fill-current" />}
          <span
            className={cn(
              "ml-auto min-w-0 truncate tabular-nums",
              !agent.archived && (needsYou ? "text-foreground/80" : failed && "text-status-failed"),
            )}
          >
            {agent.archived ? (
              <DoneSince agent={agent} />
            ) : needsYou ? (
              activityLine(agent)
            ) : progress.phase === "saved" && agent.endedAt !== null ? (
              <>
                Updated <RelativeTime at={agent.endedAt} />
              </>
            ) : (
              contextLine(progress)
            )}
          </span>
        </button>
      </div>
    </ContextMenuFor>
  );
}

/** The "└" hook joining a child row to its parent. */
export function TreeConnector({ depth }: { depth: number }) {
  return (
    <span
      aria-hidden
      className="pointer-events-none absolute top-0 h-[15px] w-2 rounded-bl-[5px] border-b border-l border-border"
      style={{ left: depth * 18 - 6 }}
    />
  );
}

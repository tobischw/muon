import { BookOpen, ChevronRight, GitFork, Pin } from "lucide-react";
import { fadeUp, isFresh } from "@/lib/motion";
import { cn } from "@/lib/utils";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { Highlighted } from "@/components/search/Highlighted";
import { RelativeTime } from "@/components/RelativeTime";
import { contextLine, contextProgress } from "@/features/project/context-progress";
import { openAgent } from "@/features/workspace/open";
import { useSelectedAgentId } from "@/features/workspace/tabs-store";
import { useAgents } from "@/store/agents-store";
import { isWithin, type AgentState } from "@/store/agents";
import { DoneSince } from "./DoneSince";
import { useRoutedModel } from "@/features/providers";
import { RunnerMark } from "@/features/runners/RunnerBadges";
import { ThreadRowPresence } from "@/features/multiplayer/PresenceAvatars";
import { LayoutSuggestionMark } from "@/features/layouts/LayoutSuggestionMark";
import { UnmergedMark } from "@/features/merging/UnmergedMark";
import { ProblemMark } from "@/features/problems/ProblemMark";
import { problemsIn } from "@/features/problems/problems";
import { ThreadMarks } from "@/features/extensions/contributions/ThreadMarks";
import { TaskProgress } from "@/features/tasks/TaskProgress";
import { Elapsed } from "./Elapsed";
import { ContextDot } from "./ContextDot";
import { StatusGlyph } from "./StatusGlyph";
import { StillRunningMark } from "@/features/processes/StillRunningMark";
import { ThreadHoverCard } from "./ThreadCard";
import { isPendingSchedule } from "@/features/schedule/schedule";
import { ScheduleGlyph } from "@/features/schedule/ScheduleGlyph";
import { ScheduleLine } from "@/features/schedule/ScheduleLine";
import { activityLine, showsActivity } from "./activity";
import { agentMenu } from "./agent-menu";
import { endFolderDrag, startAgentDrag } from "./folder-drag";
import { FadingTitle } from "./FadingTitle";
import { RenameField } from "./RenameField";
import { requestRename, useRenameRequest } from "./rename-thread";
import { isRunning } from "./status";
import { useThreadSearch } from "./thread-view-store";
import { ROW_FOCUS, rowSurface, SUBAGENT_GLYPH_Y, TOP_GLYPH_Y, TREE_INDENT } from "./tree";
import { ParentStem } from "./TreeGuide";

const ROW_BODY = "flex min-w-0 flex-1 items-start gap-2.5 pr-2 pl-2 text-left";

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
  const selectedId = useSelectedAgentId();
  const selected = selectedId === agent.info.id;
  // The thread this agent belongs to is the one open: its finished subagents' answers show.
  const threadOpen = useAgents((s) => selectedId !== null && isWithin(s, agent.info.rootId, selectedId));
  const routed = useRoutedModel(agent.info);
  const top = depth === 0;
  // Problems its agents reported, counted once per thread: what runs under it is in its count.
  const problems = useAgents((s) => (top ? problemsIn(s.agents, agent.info.id) : 0));
  const renaming = useRenameRequest((s) => s.agentId === agent.info.id);
  if (agent.info.kind === "context") return <ContextRow agent={agent} level={depth + indent} selected={selected} />;
  const scheduled = isPendingSchedule(agent) ? agent.schedule : null;
  const needsYou = agent.status === "waiting" || scheduled?.state === "blocked";
  const running = !agent.archived && isRunning(agent.status);
  // Threads lead; what runs under them (subagents, forks) is a size smaller and quieter.
  const titleSize = top ? "text-[15px]" : "text-[13px]";
  const titleTone = top ? "font-medium" : selected ? "text-foreground" : "text-foreground/80";
  // Threads and forks, not subagents: their titles come from their tasks.
  const renamable = agent.info.kind !== "subagent";
  const secondLine = Boolean(matchHint) || agent.archived || scheduled !== null || showsActivity(agent, threadOpen);

  const body = (
    <>
      {scheduled ? (
        <ScheduleGlyph agent={agent} className="mt-[3px]" />
      ) : (
        <StatusGlyph status={agent.status} className="mt-[3px]" />
      )}
      <span className="min-w-0 flex-1">
        <span className="flex items-baseline gap-2">
          {agent.info.kind === "fork" && <GitFork className="size-3 shrink-0 self-center text-muted-foreground" />}
          {renaming ? (
            <RenameField agentId={agent.info.id} title={agent.info.title} className={cn("leading-5", titleSize)} />
          ) : (
            <FadingTitle
              title={agent.info.title}
              onDoubleClick={(e) => {
                if (!renamable) return;
                e.stopPropagation();
                requestRename(agent.info.id);
              }}
              className={cn("min-w-0 truncate leading-5", titleSize, needsYou ? "font-semibold" : titleTone)}
            />
          )}
          {agent.pinned && <Pin aria-label="Pinned" className="size-3 shrink-0 self-center fill-current text-muted-foreground" />}
          {/* Where it runs, once per thread: what runs under it runs there too. */}
          {top && <RunnerMark runnerId={agent.info.runner} className="self-center" />}
          {/* Who's looking at it now. */}
          {top && <ThreadRowPresence projectId={agent.info.projectId} threadId={agent.info.id} className="self-center" />}
          {/* A layout suggested in it that you haven't answered. */}
          {top && <LayoutSuggestionMark agent={agent} className="self-center" />}
          {/* Commits of its own that aren't merged yet. */}
          {top && <UnmergedMark agent={agent} running={running} className="self-center" />}
          {/* Its agents reported problems with the task or the environment. */}
          <ProblemMark count={problems} className="self-center" />
          {/* What extensions mark it with, like an open pull request. */}
          <ThreadMarks agentId={agent.info.id} className="self-center" />
          <span className="ml-auto flex shrink-0 items-baseline gap-2 pl-1 text-xs text-muted-foreground tabular-nums">
            {/* Stopped, but something it started still runs: not quite done. */}
            {top && !running && <StillRunningMark threadId={agent.info.id} className="self-center" />}
            {projectLabel ? (
              <span className="max-w-24 truncate">{projectLabel}</span>
            ) : (
              !agent.archived && (
                <>
                  {agent.info.kind !== "subagent" && <ContextDot context={agent.context} />}
                  <TaskProgress tasks={agent.tasks} />
                  <Elapsed agent={agent} />
                </>
              )
            )}
          </span>
        </span>
        {secondLine && (
          <span
            className={cn(
              "mt-0.5 block w-fit max-w-full truncate text-xs leading-4",
              matchHint || agent.archived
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
            {matchHint ? (
              <MatchHint text={matchHint} />
            ) : agent.archived ? (
              <DoneSince agent={agent} />
            ) : scheduled ? (
              <ScheduleLine schedule={scheduled} />
            ) : (
              activityLine(agent)
            )}
          </span>
        )}
      </span>
    </>
  );

  // A subagent whose work is over steps back a little, so the ones still working stand out;
  // threads keep their full weight when done, they're still yours to read.
  const settled = agent.info.kind === "subagent" && (agent.status === "done" || agent.status === "cancelled");
  const rowBody = cn(ROW_BODY, top ? "py-2" : "py-1.5", settled && !selected && "opacity-60 hover:opacity-100");
  return (
    <ContextMenuFor items={() => agentMenu(agent)}>
      <div
        ref={isFresh(agent.startedAt) ? fadeUp : undefined}
        className={cn("group relative flex items-start", rowSurface(selected))}
        style={{ paddingLeft: (depth + indent) * TREE_INDENT }}
      >
        {/* Its children's guide line starts right under its glyph (1px: the gap below the row). */}
        {onToggle && expanded && <ParentStem level={depth + indent} glyphY={top ? TOP_GLYPH_Y : SUBAGENT_GLYPH_Y} gap={1} />}
        {/* An input can't sit inside a button, so the row stops being one while it's renamed. */}
        {renaming ? (
          <div className={rowBody}>{body}</div>
        ) : (
          // Every agent shows what it has done so far on hover. A subagent's card also says which
          // model smart models chose, which the row doesn't repeat on every subagent.
          <ThreadHoverCard agentId={agent.info.id} note={routed?.tooltip}>
            <button
              type="button"
              onClick={() => openAgent(agent.info.id)}
              onDoubleClick={() => openAgent(agent.info.id, { keep: true })}
              draggable
              onDragStart={(e) => startAgentDrag(e, agent)}
              onDragEnd={endFolderDrag}
              className={cn(rowBody, ROW_FOCUS)}
            >
              {body}
            </button>
          </ThreadHoverCard>
        )}
        {onToggle && (
          <button
            type="button"
            aria-label={expanded ? "Collapse" : "Expand"}
            onClick={onToggle}
            className={cn(
              "mr-1 grid size-5 shrink-0 place-items-center rounded-md text-muted-foreground/70 outline-none transition-opacity hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/60",
              top ? "mt-2" : "mt-1.5",
              // Collapsed, it shows on hover or focus; open, it stays to say so.
              !expanded && "opacity-0 group-hover:opacity-100 focus-visible:opacity-100",
            )}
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
        className={cn("relative", rowSurface(selected))}
        style={{ paddingLeft: level * TREE_INDENT }}
      >
        <button
          type="button"
          onClick={() => openAgent(agent.info.id)}
          onDoubleClick={() => openAgent(agent.info.id, { keep: true })}
          draggable
          onDragStart={(e) => startAgentDrag(e, agent)}
          onDragEnd={endFolderDrag}
          className={cn(
            "flex w-full min-w-0 items-center gap-2.5 px-2 py-1.5 text-left text-[13px] leading-5 text-muted-foreground hover:text-foreground",
            ROW_FOCUS,
          )}
        >
          <BookOpen className="size-3.5 shrink-0" />
          <span className="shrink-0">{agent.info.title}</span>
          {agent.pinned && <Pin aria-label="Pinned" className="size-3 shrink-0 fill-current" />}
          <span
            className={cn(
              "ml-auto min-w-0 truncate text-xs tabular-nums",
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

/** Where a search matched outside the title, with the query's words marked. */
function MatchHint({ text }: { text: string }) {
  const query = useThreadSearch((s) => s.query);
  return <Highlighted text={text} query={query} />;
}

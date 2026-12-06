import { ChevronRight, Folder, FolderCheck, GitFork, ListTree, PanelsTopLeft, Plus, Search } from "lucide-react";
import clsx from "clsx";
import { formatDuration } from "../../../src/features/agents/format.ts";
import { DockHeader, HeaderIcon } from "./DockHeader";
import { StatusGlyph } from "./Glyphs";
import { DONE_COUNT, SELECTED_THREAD, taskProgress, threadsOf, type AgentFrame, type Frame } from "./timeline";
// The tree's geometry, as in src/features/agents/tree.ts, so guides meet the glyphs.
const TREE_INDENT = 18;
/** A top-level row's glyph center from its top (8px padding plus half a line), and a subagent's (6px). */
const TOP_GLYPH_Y = 19;
const SUBAGENT_GLYPH_Y = 16;
/** Where a parent's line starts below its glyph's center: just clear of the 14px glyph. */
const STEM_GAP = 9;
/** The guide for a row's children sits under that row's glyph: its 8px padding plus half the glyph. */
const guideLeft = (level: number) => level * TREE_INDENT + 15;

/** A quiet header, a step below thread titles (src/features/agents/tree.ts FOLDER_NAME). */
const FOLDER_NAME = "text-sm font-medium leading-5 text-foreground/75";

/** The sidebar's Threads view (src/features/workspace/panels/ThreadsPanel.tsx). */
export function ThreadsPanel({ frame }: { frame: Frame }) {
  const waiting = frame.agents.filter((a) => a.status === "waiting");
  return (
    <div className="flex h-full min-h-0 flex-col">
      <DockHeader
        sidebar
        lead={<ListTree className="size-3.5 shrink-0 text-muted-foreground" />}
        title="Threads"
        actions={
          <HeaderIcon>
            <PanelsTopLeft className="size-3.5" />
          </HeaderIcon>
        }
      />
      <div className="flex items-center gap-0.5 px-2 pt-2 pb-1">
        <div className="flex min-w-0 flex-1 items-center gap-2.5 rounded-lg bg-foreground/[0.045] py-1.5 pr-2 pl-2">
          <Plus className="size-3.5 shrink-0" />
          <span className={clsx("min-w-0 flex-1 truncate text-foreground", FOLDER_NAME)}>New thread</span>
        </div>
        <span className="grid size-8 shrink-0 place-items-center text-muted-foreground">
          <Search className="size-4" />
        </span>
        <span className="grid size-8 shrink-0 place-items-center text-muted-foreground">
          <Folder className="size-4" />
        </span>
      </div>
      {/* Listed once, up here, while they wait; they leave their place in the tree meanwhile. */}
      {waiting.length > 0 && (
        <section className="mx-2 mb-2 flex flex-col gap-1 border-b pb-2">
          <h2 className="flex items-center gap-1.5 px-2 py-1 text-xs font-medium text-muted-foreground">
            Waiting on you
            <span className="tabular-nums">{waiting.length}</span>
          </h2>
          {waiting.map((agent) => (
            <AgentBranch key={agent.id} agent={agent} frame={frame} />
          ))}
        </section>
      )}
      <div className="min-h-0 flex-1 px-2">
        {/* Branches that don't fit wrap into a second column, outside the clip, so the window's
            bottom edge never cuts one in half as the tree grows. */}
        <div className="flex h-full flex-col flex-wrap content-start gap-1 overflow-hidden *:w-full">
          {threadsOf(frame)
            .filter((thread) => thread.status !== "waiting")
            .map((thread) => (
              <AgentBranch key={thread.id} agent={thread} frame={frame} />
            ))}
          <DoneFolder />
        </div>
      </div>
    </div>
  );
}

/** An agent with its subagents below, each joined by a line that curves into its glyph. */
function AgentBranch({ agent, frame }: { agent: AgentFrame; frame: Frame }) {
  const children = agent.childIds.map((id) => frame.byId[id]);
  return (
    <div className="flex flex-col gap-px">
      <AgentRow agent={agent} expanded={children.length > 0} />
      {children.length > 0 && (
        <div className="relative flex flex-col gap-px">
          {children.map((child, i) => (
            <div key={child.id} className="relative">
              {i < children.length - 1 && (
                <span className="pointer-events-none absolute top-0 -bottom-px w-px bg-tree-line" style={{ left: guideLeft(agent.depth) }} />
              )}
              <span
                className="pointer-events-none absolute top-0 w-[9px] rounded-bl-[6px] border-b border-l border-tree-line"
                style={{ left: guideLeft(agent.depth), height: SUBAGENT_GLYPH_Y }}
              />
              <AgentBranch agent={child} frame={frame} />
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

/** One agent: status, title, progress and time, then what it's doing. A new row fades in. */
function AgentRow({ agent, expanded }: { agent: AgentFrame; expanded: boolean }) {
  const top = agent.depth === 0;
  const needsYou = agent.status === "waiting";
  const progress = taskProgress(agent.tasks);
  return (
    <div
      className={clsx("relative flex animate-fade-in items-start rounded-lg", agent.id === SELECTED_THREAD && "bg-foreground/[0.055]")}
      style={{ paddingLeft: agent.depth * TREE_INDENT }}
    >
      {/* Its children's guide line starts right under its glyph. */}
      {expanded && (
        <span
          className="pointer-events-none absolute -bottom-px w-px bg-tree-line"
          style={{ left: guideLeft(agent.depth), top: (top ? TOP_GLYPH_Y : SUBAGENT_GLYPH_Y) + STEM_GAP }}
        />
      )}
      <div className={clsx("flex min-w-0 flex-1 items-start gap-2.5 px-2", top ? "py-2" : "py-1.5")}>
        <StatusGlyph status={agent.status} className="mt-[3px]" />
        <span className="min-w-0 flex-1">
          <span className="flex items-baseline gap-2">
            {agent.kind === "fork" && <GitFork className="size-3 shrink-0 self-center text-muted-foreground" />}
            <span
              className={clsx(
                "min-w-0 truncate leading-5",
                top ? "text-[15px]" : "text-[13px]",
                needsYou ? "font-semibold" : top ? "font-medium" : "text-foreground/80",
              )}
            >
              {agent.title}
            </span>
            <span className="ml-auto flex shrink-0 items-baseline gap-2 pl-1 text-xs text-muted-foreground tabular-nums">
              {progress && <span>{progress}</span>}
              {agent.elapsedMs > 0 && <span>{formatDuration(agent.elapsedMs)}</span>}
            </span>
          </span>
          <span
            className={clsx(
              "mt-0.5 block w-fit max-w-full truncate text-xs leading-4",
              needsYou ? "text-foreground/80" : agent.status === "working" ? "shimmer-text" : "text-muted-foreground",
            )}
          >
            {agent.activity}
          </span>
        </span>
      </div>
      {expanded && (
        <span className={clsx("mr-1 grid size-5 shrink-0 place-items-center text-muted-foreground/70", top ? "mt-2" : "mt-1.5")}>
          <ChevronRight className="size-3.5 rotate-90" />
        </span>
      )}
    </div>
  );
}

/** Done, as a folded folder at the end of the tree (src/features/agents/DoneSection.tsx). */
function DoneFolder() {
  return (
    <div className="flex items-center gap-2.5 px-2 py-1.5">
      <FolderCheck className="size-3.5 shrink-0 text-muted-foreground" />
      <span className={clsx("min-w-0 flex-1 truncate", FOLDER_NAME)}>Done</span>
      <span className="text-xs text-muted-foreground tabular-nums">{DONE_COUNT}</span>
    </div>
  );
}

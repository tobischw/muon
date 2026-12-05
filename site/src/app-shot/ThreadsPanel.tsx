import { ChevronRight, FolderTree, GitFork, ListTree, Plus } from "lucide-react";
import clsx from "clsx";
import { formatDuration } from "../../../src/features/agents/format.ts";
import { DockTabs } from "./DockTabs";
import { StatusGlyph } from "./Glyphs";
import { DONE_THREADS, SELECTED_THREAD, taskProgress, threadsOf, type AgentFrame, type Frame } from "./timeline";

const DEPTH_INDENT = 18;

/** The sidebar's Threads panel (src/features/workspace/panels/ThreadsPanel.tsx). */
export function ThreadsPanel({ frame }: { frame: Frame }) {
  const waiting = frame.agents.filter((a) => a.status === "waiting");
  return (
    <div className="flex h-full min-h-0 flex-col">
      <DockTabs
        tabs={[
          { label: "Threads", lead: <ListTree className="size-3.5 shrink-0 text-muted-foreground" />, visible: true },
          { label: "Files", lead: <FolderTree className="size-3.5 shrink-0 text-muted-foreground" /> },
        ]}
      />
      <div className="p-2">
        <div className="flex h-9 items-center gap-2 rounded-md border bg-background px-3 text-sm font-medium shadow-xs dark:bg-white/[0.04]">
          <Plus className="size-4" />
          New thread
          <span className="ml-auto font-mono text-[11px] font-normal opacity-60">⌘N</span>
        </div>
      </div>
      {waiting.length > 0 && (
        <section className="mb-2 border-b pb-2">
          <h2 className="flex items-center gap-1.5 px-4 pt-1 pb-1 text-xs text-muted-foreground">
            Waiting on you
            <span className="tabular-nums">{waiting.length}</span>
          </h2>
          {waiting.map((agent) => (
            <AgentRow key={agent.id} agent={agent} depth={0} />
          ))}
        </section>
      )}
      <div className="min-h-0 flex-1 px-1.5">
        {/* Rows that don't fit wrap into a second column, outside the clip, so the window's
            bottom edge never cuts a row in half as the tree grows. */}
        <div className="flex h-full flex-col flex-wrap content-start gap-px overflow-hidden *:w-full">
          {/* The app also lists a waiting thread in the tree; once is clearer in a still picture. */}
          {threadsOf(frame)
            .filter((thread) => thread.status !== "waiting")
            .map((thread) => (
              <AgentBranch key={thread.id} agent={thread} frame={frame} />
            ))}
          <DoneSection />
        </div>
      </div>
    </div>
  );
}

function AgentBranch({ agent, frame }: { agent: AgentFrame; frame: Frame }) {
  return (
    <>
      <AgentRow agent={agent} depth={agent.depth} expandable={agent.childIds.length > 0} />
      {agent.childIds.map((id) => (
        <AgentBranch key={id} agent={frame.byId[id]} frame={frame} />
      ))}
    </>
  );
}

/** One agent: status, title, live activity, task progress and elapsed time. A new row fades in. */
function AgentRow({ agent, depth, expandable }: { agent: AgentFrame; depth: number; expandable?: boolean }) {
  const needsYou = agent.status === "waiting";
  const progress = taskProgress(agent.tasks);
  return (
    <div
      className={clsx("relative flex animate-fade-in items-start rounded-md", agent.id === SELECTED_THREAD && "bg-accent")}
      style={{ paddingLeft: depth * DEPTH_INDENT }}
    >
      {depth > 0 && <TreeConnector depth={depth} />}
      <div className="flex min-w-0 flex-1 items-start gap-2.5 py-1.5 pr-2 pl-2">
        <StatusGlyph status={agent.status} color={agent.color} className="mt-[3px]" />
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-2">
            {agent.kind === "fork" && <GitFork className="size-3 shrink-0 text-muted-foreground" />}
            <span className={clsx("truncate", depth === 0 ? "text-[15px]" : "text-sm", needsYou && "font-semibold")}>
              {agent.title}
            </span>
          </span>
          <span className={clsx("mt-0.5 block truncate text-xs", needsYou ? "text-foreground/80" : "text-muted-foreground")}>
            {agent.activity}
          </span>
        </span>
        <span className="mt-0.5 flex shrink-0 gap-2 text-xs text-muted-foreground tabular-nums">
          {progress && <span>{progress}</span>}
          {agent.elapsedMs > 0 && <span>{formatDuration(agent.elapsedMs)}</span>}
        </span>
      </div>
      {expandable && (
        <span className="mt-1.5 mr-1 grid size-5 place-items-center text-muted-foreground">
          <ChevronRight className="size-3.5 rotate-90" />
        </span>
      )}
    </div>
  );
}

/** The "└" hook joining a child row to its parent. */
function TreeConnector({ depth }: { depth: number }) {
  return (
    <span
      className="pointer-events-none absolute top-0 h-[15px] w-2 rounded-bl-[5px] border-b border-l border-border"
      style={{ left: depth * DEPTH_INDENT - 6 }}
    />
  );
}

/** The Done header and its threads, as separate rows of the tree so each one wraps out whole. */
function DoneSection() {
  const [first, ...rest] = DONE_THREADS;
  return (
    <>
      {/* The header travels with the first thread, so it never shows without one. */}
      <div className="mt-3 flex flex-col gap-px">
        <div className="flex items-center gap-1.5 px-2 py-1 text-xs font-medium text-muted-foreground">
          <ChevronRight className="size-3.5 rotate-90" />
          Done
          <span className="rounded-full bg-muted px-1.5 text-[11px] tabular-nums">{DONE_THREADS.length}</span>
        </div>
        <DoneRow thread={first} />
      </div>
      {rest.map((thread) => (
        <DoneRow key={thread.id} thread={thread} />
      ))}
    </>
  );
}

function DoneRow({ thread }: { thread: (typeof DONE_THREADS)[number] }) {
  return (
    <div className="flex items-start gap-2.5 py-1.5 pr-2 pl-2 opacity-70">
      <StatusGlyph status="done" color={thread.color} className="mt-[3px]" />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[15px]">{thread.title}</span>
        <span className="mt-0.5 block truncate text-xs text-muted-foreground">Done · {thread.since}</span>
      </span>
    </div>
  );
}

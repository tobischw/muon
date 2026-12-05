import { useMemo, useRef } from "react";
import { AgentPanel } from "./AgentPanel";
import { TasksPanel } from "./TasksPanel";
import { ThreadsPanel } from "./ThreadsPanel";
import { TitleBar } from "./TitleBar";
import { frameAt, SELECTED_THREAD } from "./timeline";
import { useShotClock } from "./use-shot-clock";

const SUMMARY =
  "The Muon app window: a project with three threads. One thread runs subagents in parallel while its task list fills in, another runs alongside a fork, and a third waits for approval to run a database migration.";

/**
 * The hero product shot: a live recreation of Muon's window, playing a scripted loop of
 * agents at work (timeline.ts). It fills its container's width. Narrow containers keep only
 * the thread tree; the transcript appears from 768px and the tasks panel from 1024px.
 */
export function AppShot({ startAt = 0 }: { startAt?: number }) {
  const ref = useRef<HTMLElement>(null);
  const seconds = Math.floor(useShotClock(ref, startAt) * 4) / 4;
  const frame = useMemo(() => frameAt(seconds), [seconds]);
  const thread = frame.byId[SELECTED_THREAD];
  const running = frame.agents.filter((a) => a.status === "working").length;

  return (
    <figure ref={ref} aria-label={SUMMARY} className="@container/window m-0 w-full">
      <div
        aria-hidden
        className="flex h-[548px] cursor-default flex-col overflow-hidden rounded-xl border bg-background text-[15px] shadow-[0_24px_60px_-28px_rgb(0_0_0/0.28)] select-none @3xl/window:h-[640px]"
      >
        <TitleBar running={running} />
        <div className="flex min-h-0 flex-1">
          <aside className="w-full shrink-0 @3xl/window:w-[296px] @3xl/window:border-r">
            <ThreadsPanel frame={frame} />
          </aside>
          <section className="hidden min-w-0 flex-1 @3xl/window:block">
            <AgentPanel thread={thread} frame={frame} />
          </section>
          <aside className="hidden w-[272px] shrink-0 border-l @5xl/window:block">
            <TasksPanel thread={thread} frame={frame} />
          </aside>
        </div>
      </div>
    </figure>
  );
}

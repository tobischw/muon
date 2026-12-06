import { useMemo, useRef, type ReactNode } from "react";
import clsx from "clsx";
import { ActivityBar } from "./ActivityBar";
import { AgentPanel } from "./AgentPanel";
import { ThreadsPanel } from "./ThreadsPanel";
import { TitleBar } from "./TitleBar";
import { frameAt, SELECTED_THREAD } from "./timeline";
import { useShotClock } from "./use-shot-clock";

const SUMMARY =
  "The Muon app window: a project with four threads. One thread runs subagents in parallel while its dev server runs and its task list fills in, another runs alongside a fork, one is done, and one waits for approval to run a database migration.";

/**
 * The hero product shot: a live recreation of Muon's window, playing a scripted loop of
 * agents at work (timeline.ts). It fills its container's width. Narrow containers keep the
 * activity bar and the thread tree; the thread itself appears from 768px.
 */
export function AppShot({ startAt = 0 }: { startAt?: number }) {
  const ref = useRef<HTMLElement>(null);
  const seconds = Math.floor(useShotClock(ref, startAt) * 4) / 4;
  const frame = useMemo(() => frameAt(seconds), [seconds]);
  const thread = frame.byId[SELECTED_THREAD];
  const running = frame.agents.filter((a) => a.status === "working").length;
  const waiting = frame.agents.filter((a) => a.status === "waiting").length;

  return (
    <figure ref={ref} aria-label={SUMMARY} className="@container/window m-0 w-full">
      <div
        aria-hidden
        className="flex h-[560px] cursor-default flex-col overflow-hidden rounded-xl border bg-background text-[15px] shadow-[0_24px_60px_-28px_rgb(0_0_0/0.28)] select-none @3xl/window:h-[748px]"
      >
        <TitleBar running={running} />
        {/* The floating dock: the bar and the gaps on a slightly deeper ground, each group a card. */}
        <div className="flex min-h-0 flex-1 bg-ground p-1 pl-0">
          {/* One process runs: the dev server. */}
          <ActivityBar waiting={waiting} changed={frame.changedFiles} processes={1} />
          <Card className="min-w-0 flex-1 @3xl/window:w-[264px] @3xl/window:flex-none @5xl/window:w-[296px]">
            <ThreadsPanel frame={frame} />
          </Card>
          <Card className="hidden min-w-0 flex-1 @3xl/window:block">
            <AgentPanel thread={thread} frame={frame} />
          </Card>
        </div>
      </div>
    </figure>
  );
}

function Card({ className, children }: { className: string; children: ReactNode }) {
  return <section className={clsx("m-1 overflow-hidden rounded-xl border bg-background", className)}>{children}</section>;
}

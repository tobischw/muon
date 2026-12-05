import { Layers } from "lucide-react";
import { formatDuration } from "../../../src/features/agents/format.ts";
import { Composer } from "./Composer";
import { DockTabs } from "./DockTabs";
import { StatusGlyph } from "./Glyphs";
import { SubagentCard } from "./SubagentCard";
import { openCardId, type AgentFrame, type Frame } from "./timeline";

/**
 * The selected thread in the center of the dock (src/features/chat/AgentView.tsx): its
 * transcript, held to the bottom like the app's, and the composer. Spacing is a little
 * tighter than the app's so the prompt stays in view at the loop's busiest moment.
 */
export function AgentPanel({ thread, frame }: { thread: AgentFrame; frame: Frame }) {
  const openId = openCardId(frame, thread.id);
  return (
    <div className="@container/center flex h-full min-h-0 flex-col">
      <DockTabs focused tabs={[{ label: thread.title, lead: <StatusGlyph status={thread.status} color={thread.color} className="size-3" />, visible: true }]} />
      <div className="flex min-h-0 flex-1 flex-col justify-end overflow-hidden">
        <div className="mx-auto flex w-full max-w-3xl flex-col gap-4 px-6 pt-1 pb-4">
          <UserMessage />
          <CollapsedSteps label="Read 6 files, edited 3" steps={9} />
          <p className="text-base leading-relaxed">
            I'll build the payment sheet and the tests in parallel.
          </p>
          <div className="flex flex-col gap-2">
            {thread.childIds.map((id) => (
              <SubagentCard key={id} agent={frame.byId[id]} open={id === openId} />
            ))}
          </div>
          <LiveLine agent={thread} />
        </div>
      </div>
      <Composer />
    </div>
  );
}

function UserMessage() {
  return (
    <div className="max-w-[85%] self-end rounded-2xl rounded-br-md border bg-muted px-4 py-2.5 text-base">
      Add Apple Pay to checkout, with tests.
    </div>
  );
}

/** A folded run of earlier steps: one quiet line (src/features/chat/tidy/CollapsedSteps.tsx). */
function CollapsedSteps({ label, steps }: { label: string; steps: number }) {
  return (
    <div className="flex min-h-7 items-center gap-2.5 text-muted-foreground">
      <Layers className="size-4 shrink-0" />
      <span className="min-w-0 flex-1 truncate text-foreground/90">{label}</span>
      <span className="shrink-0 text-xs tabular-nums">{steps} steps</span>
    </div>
  );
}

/** What the thread is doing right now, at the end of its transcript. */
function LiveLine({ agent }: { agent: AgentFrame }) {
  return (
    <div className="flex items-center gap-2.5 text-sm text-muted-foreground">
      <StatusGlyph status={agent.status} color={agent.color} />
      <span className="min-w-0 truncate text-foreground/80">{agent.activity}</span>
      <span>·</span>
      <span className="shrink-0 tabular-nums">{formatDuration(agent.elapsedMs)}</span>
      <span className="ml-auto shrink-0 text-xs">
        <span className="font-mono">Esc</span> to stop
      </span>
    </div>
  );
}

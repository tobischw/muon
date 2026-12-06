import { Ellipsis, FileText, PanelsTopLeft, Square, SquarePen, SquareTerminal, Terminal, type LucideIcon } from "lucide-react";
import { formatDuration } from "../../../src/features/agents/format.ts";
import { Composer } from "./Composer";
import { DockHeader, HeaderIcon } from "./DockHeader";
import { StatusGlyph } from "./Glyphs";
import { ProcessCard, TaskCard } from "./StackCards";
import { SubagentCard } from "./SubagentCard";
import { openCardId, type AgentFrame, type Frame } from "./timeline";

/** The thread view's one centered column (src/features/chat/column.ts); rows outside boxes inset to their contents. */
const COLUMN = "mx-auto w-full max-w-[50rem] px-4";
const COLUMN_INSET = "px-[17px]";

/**
 * The selected thread in its dock card (src/features/chat/AgentView.tsx): its transcript in one
 * centered column, held to the bottom like the app's, then the stack of process and task cards
 * and the composer. Spacing is a little tighter than the app's so the prompt stays in view.
 */
export function AgentPanel({ thread, frame }: { thread: AgentFrame; frame: Frame }) {
  const openId = openCardId(frame, thread.id);
  return (
    <div className="@container/center flex h-full min-h-0 flex-col">
      <DockHeader
        focused
        running={thread.status === "working"}
        lead={<StatusGlyph status={thread.status} className="size-3" />}
        title={thread.title}
        after={
          <HeaderIcon>
            <SquarePen className="size-3.5" />
          </HeaderIcon>
        }
        actions={
          <>
            <HeaderIcon>
              <span className="flex items-center gap-1">
                <Terminal className="size-3.5" />
                <span className="font-mono text-[11px] tabular-nums">1</span>
              </span>
            </HeaderIcon>
            <HeaderIcon>
              <Square className="size-3 fill-current" />
            </HeaderIcon>
            <HeaderIcon>
              <Ellipsis className="size-3.5" />
            </HeaderIcon>
            <HeaderIcon>
              <PanelsTopLeft className="size-3.5" />
            </HeaderIcon>
          </>
        }
      />
      <div className="flex min-h-0 flex-1 flex-col justify-end overflow-hidden">
        <div className={COLUMN}>
          <div className={`${COLUMN_INSET} flex flex-col gap-3 pt-1 pb-2`}>
            <UserMessage />
            <FoldedCalls icon={FileText} label="Read 4 files" detail="CheckoutForm.tsx, cart.ts, stripe.ts, totals.ts" count="612 lines" />
            {/* A narrow thread wraps its lines; it drops one so the prompt stays in view. */}
            <div className="hidden @lg/center:block">
              <FoldedCalls icon={SquareTerminal} label="Ran 6 commands" failed={2} detail="pnpm test, pnpm tsc" />
            </div>
            <p className="text-base leading-relaxed">I'll build the payment sheet and the tests in parallel.</p>
            <div className="flex flex-col gap-2">
              {thread.childIds.map((id) => (
                <SubagentCard key={id} agent={frame.byId[id]} open={id === openId} />
              ))}
            </div>
            <LiveLine agent={thread} />
          </div>
        </div>
      </div>
      <div className={COLUMN}>
        <ProcessCard process={frame.process} />
        <TaskCard tasks={thread.tasks} />
        <Composer />
      </div>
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

interface FoldedCallsProps {
  icon: LucideIcon;
  label: string;
  failed?: number;
  /** The distinct targets, after the label. */
  detail: string;
  count?: string;
}

/** A run of repeated calls folded into one line, like the tool rows it stands for (src/features/chat/tidy/CollapsedSteps.tsx). */
function FoldedCalls({ icon: Icon, label, failed, detail, count }: FoldedCallsProps) {
  return (
    <div className="flex min-h-7 items-center gap-2.5 text-muted-foreground">
      <Icon className="size-4 shrink-0" />
      <span className="min-w-0 truncate">
        {label}
        {failed ? (
          <>
            {" · "}
            <span className="text-status-failed">{failed}</span> failed
          </>
        ) : null}
        <span className="ml-2 text-muted-foreground/70">{detail}</span>
      </span>
      {count && <span className="ml-auto shrink-0 font-mono text-xs tabular-nums">{count}</span>}
    </div>
  );
}

/** What the thread is doing right now, at the end of its transcript. */
function LiveLine({ agent }: { agent: AgentFrame }) {
  return (
    <div className="flex items-center gap-2.5 text-sm text-muted-foreground">
      <StatusGlyph status={agent.status} className="size-4" />
      <span className="min-w-0 truncate shimmer-text">{agent.activity}</span>
      <span>·</span>
      <span className="shrink-0 tabular-nums">{formatDuration(agent.elapsedMs)}</span>
      <span className="ml-auto shrink-0 text-xs">
        <span className="font-mono">Esc</span> to stop
      </span>
    </div>
  );
}

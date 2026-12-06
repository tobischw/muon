import { useRef, useState, type ReactNode } from "react";
import { HoverCard } from "radix-ui";
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { ThreadParticipants } from "@/features/multiplayer/ThreadParticipants";
import { StatusGlyph } from "./StatusGlyph";
import { cardFigures, cardRows, cardSubtitle, type CardFigure } from "./thread-card";
import { threadStats } from "./thread-stats";

/** How long the pointer rests on a row before its card opens. */
const OPEN_DELAY_MS = 500;

/**
 * Opens an agent's card when its row is hovered or focused. Pressing the row (to open, drag or
 * right-click it) means the user is busy with it, so no card shows until the pointer leaves.
 */
export function ThreadHoverCard({ agentId, note, children }: { agentId: AgentId; note?: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const pressed = useRef(false);
  return (
    <HoverCard.Root open={open} onOpenChange={(next) => setOpen(next && !pressed.current)} openDelay={OPEN_DELAY_MS} closeDelay={100}>
      <HoverCard.Trigger
        asChild
        onPointerDown={() => {
          pressed.current = true;
          setOpen(false);
        }}
        onPointerLeave={() => {
          pressed.current = false;
        }}
      >
        {children}
      </HoverCard.Trigger>
      <HoverCard.Portal>
        <HoverCard.Content
          side="right"
          align="start"
          sideOffset={10}
          collisionPadding={12}
          className="z-50 outline-none data-[state=open]:animate-in data-[state=open]:fade-in-0 data-[state=open]:zoom-in-98"
        >
          <ThreadCard agentId={agentId} note={note} />
        </HoverCard.Content>
      </HoverCard.Portal>
    </HoverCard.Root>
  );
}

/**
 * What a thread or subagent has done so far, in a few numbers, with its own subagents rolled in.
 * Mounted only while open, so it's worked out on hover. `note` is one quiet line at the end.
 */
export function ThreadCard({ agentId, note }: { agentId: AgentId; note?: string }) {
  const agents = useAgents((s) => s.agents);
  const models = useWorkspace((s) => s.models);
  const thread = agents[agentId];
  const now = Date.now();
  const stats = threadStats(agents, agentId, models, now);
  if (!thread || !stats) return null;
  const figures = cardFigures(stats);
  const rows = cardRows(stats);

  return (
    <div className="w-80 max-w-[calc(100vw-24px)] rounded-lg border bg-popover p-4 text-popover-foreground shadow-md">
      <div className="flex items-start gap-2.5">
        <StatusGlyph status={thread.status} className="mt-[3px]" />
        <div className="min-w-0">
          <p className="line-clamp-2 text-[15px] leading-5 font-medium">{thread.info.title}</p>
          <p className="mt-0.5 text-xs text-muted-foreground">{cardSubtitle(stats, now)}</p>
        </div>
      </div>
      {figures.length > 0 && (
        <dl className="mt-4 flex justify-between gap-3">
          {figures.map((figure) => (
            <Figure key={figure.label} figure={figure} />
          ))}
        </dl>
      )}
      {rows.length > 0 && (
        <dl className="mt-4 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5 border-t pt-3 text-xs leading-4">
          {rows.map((row) => (
            <div key={row.label} className="contents">
              <dt className="text-muted-foreground">{row.label}</dt>
              <dd className="min-w-0 tabular-nums">
                {row.values.map((value, i) => (
                  <span key={value} className="block">
                    {value}
                    {i === 0 && row.alert && <span className="text-status-failed"> · {row.alert}</span>}
                  </span>
                ))}
              </dd>
            </div>
          ))}
        </dl>
      )}
      <ThreadParticipants agentId={agentId} />
      {note && <p className="mt-3 border-t pt-3 text-xs text-muted-foreground">{note}</p>}
    </div>
  );
}

function Figure({ figure }: { figure: CardFigure }) {
  return (
    <div className="flex min-w-0 flex-col">
      <dt className="text-[11px] whitespace-nowrap text-muted-foreground">{figure.label}</dt>
      <dd className="mt-0.5 text-[15px] leading-5 font-medium whitespace-nowrap tabular-nums">{figure.value}</dd>
      {(figure.alert || figure.note) && (
        <dd className="text-[11px] text-muted-foreground tabular-nums">
          {figure.alert && <span className="text-status-failed">{figure.alert}</span>}
          {figure.alert && figure.note && " · "}
          {figure.note}
        </dd>
      )}
    </div>
  );
}

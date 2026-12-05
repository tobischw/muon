import { X } from "lucide-react";
import { useEffect, useMemo, useRef } from "react";
import { toast } from "sonner";
import { StackCard } from "@/features/chat/StackCard";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { canDismiss, isPinnedWidget, isWaiting, type WidgetItem } from "./item";
import { isClosed, newlyWaiting, pinnedSummary, pinnedVersions, waitingIds } from "./pinned";
import { usePinnedDock } from "./pinned-store";
import { WidgetView } from "./WidgetView";

/**
 * The agent's pinned widgets (latest version of each), the top card of the stack above its
 * composer. Collapsed, it's one line of titles; open, the widgets in compact form. Closing hides it
 * until something new is pinned. Collapsed or closed, the widgets stay mounted, so edits survive.
 * Keyed by agent where it's used, so a widget already waiting in another thread isn't news.
 */
export function PinnedDock({ agent }: { agent: AgentState }) {
  const agentId = agent.info.id;
  const items = useMemo(() => agent.transcript.filter(isPinnedWidget), [agent.transcript]);
  const open = usePinnedDock((s) => s.open);
  const setOpen = usePinnedDock((s) => s.setOpen);
  const closedOn = usePinnedDock((s) => s.closed[agentId]);
  const closed = isClosed(closedOn, items);
  useOpenForNewWaiting(items);
  useForgetReopenedClose(agentId, closedOn !== undefined && !closed);
  if (items.length === 0) return null;
  const waiting = items.some(isWaiting);

  return (
    <div hidden={closed}>
      <StackCard
        label="Pinned"
        open={open}
        onOpenChange={setOpen}
        keepMounted
        summary={
          <span className="min-w-0 truncate">
            Pinned<span className="text-muted-foreground"> · {pinnedSummary(items)}</span>
          </span>
        }
        meta={
          waiting && <span aria-label="Waiting for you" className="ml-auto size-1.5 shrink-0 animate-pulse-dot rounded-full bg-status-waiting" />
        }
        // A widget its agent waits on can't be put out of sight.
        actions={!waiting && <CloseButton onClick={() => usePinnedDock.getState().close(agentId, pinnedVersions(items))} />}
      >
        <div className="max-h-[40vh] divide-y overflow-y-auto">
          {items.map((item) => (
            <WidgetView
              key={item.key}
              agentId={agentId}
              item={item}
              compact
              shown={open && !closed}
              actions={canDismiss(item) && <DismissButton agentId={agentId} widgetId={item.widget.id} />}
            />
          ))}
        </div>
      </StackCard>
    </div>
  );
}

/** A widget that starts waiting for the user opens the card; nothing else does. */
function useOpenForNewWaiting(items: readonly WidgetItem[]) {
  const ids = useMemo(() => waitingIds(items), [items]);
  const seen = useRef<string[] | null>(null);
  useEffect(() => {
    if (newlyWaiting(seen.current, ids)) usePinnedDock.getState().setOpen(true);
    seen.current = ids;
  }, [ids]);
}

/** Once something new reopened a closed card, it stays open until the user closes it again. */
function useForgetReopenedClose(agentId: AgentId, reopened: boolean) {
  useEffect(() => {
    if (reopened) usePinnedDock.getState().forget(agentId);
  }, [agentId, reopened]);
}

function CloseButton({ onClick }: { onClick: () => void }) {
  return (
    <button
      type="button"
      aria-label="Close pinned"
      title="Close until something new is pinned"
      onClick={onClick}
      className="mr-2 grid size-6 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
    >
      <X className="size-3.5" />
    </button>
  );
}

/** Small and quiet: shown on hover or focus, at the end of the widget's header. */
function DismissButton({ agentId, widgetId }: { agentId: AgentId; widgetId: string }) {
  const dismiss = () => {
    api.dismissWidget(agentId, widgetId).catch((err: unknown) => toast.error("Couldn't dismiss", { description: String(err) }));
  };
  return (
    <button
      type="button"
      aria-label="Dismiss"
      title="Dismiss"
      onClick={dismiss}
      className="grid size-5 place-items-center rounded-md text-muted-foreground opacity-0 transition-opacity group-focus-within/widget:opacity-100 group-hover/widget:opacity-100 hover:text-foreground focus-visible:opacity-100"
    >
      <X className="size-3" />
    </button>
  );
}

import { ChevronRight, Pin, X } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import type { AgentState } from "@/store/agents";
import { canDismiss, isPinnedWidget } from "./item";
import { WidgetView } from "./WidgetView";

/**
 * The agent's pinned widgets, latest version of each, in a slim bar above the transcript.
 * Collapsing hides rather than unmounts them, so edits in progress survive.
 */
export function PinnedWidgets({ agent }: { agent: AgentState }) {
  const [open, setOpen] = useState(true);
  const items = agent.transcript.filter(isPinnedWidget);
  if (items.length === 0) return null;
  const waiting = items.some((item) => item.widget.waiting && item.submitted === null);
  const titles = items.map((item) => item.widget.title || "Widget").join(" · ");

  return (
    <section aria-label="Pinned widgets" className="shrink-0 border-b">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
        className="flex h-7 w-full min-w-0 items-center gap-1.5 px-4 text-xs text-muted-foreground transition-colors hover:text-foreground"
      >
        <ChevronRight className={cn("size-3.5 shrink-0 transition-transform", open && "rotate-90")} />
        <Pin className="size-3 shrink-0" />
        <span className="shrink-0">Pinned</span>
        {!open && <span className="min-w-0 truncate text-muted-foreground/80">{titles}</span>}
        {waiting && <span aria-label="Waiting for you" className="ml-auto size-1.5 shrink-0 animate-pulse-dot rounded-full bg-status-waiting" />}
      </button>
      <div hidden={!open} className="flex items-start gap-2 overflow-x-auto px-4 pb-2.5">
        {items.map((item) => (
          <div key={item.key} className="group relative w-80 shrink-0">
            <div className="max-h-72 overflow-y-auto">
              <WidgetView agentId={agent.info.id} item={item} compact />
            </div>
            {canDismiss(item) && <DismissButton agentId={agent.info.id} widgetId={item.widget.id} />}
          </div>
        ))}
      </div>
    </section>
  );
}

/** Shown on hover or focus, over the widget's top-right corner. */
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
      className="absolute top-1.5 right-1.5 grid size-5 place-items-center rounded-md bg-background text-muted-foreground opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100"
    >
      <X className="size-3.5" />
    </button>
  );
}

import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { COLUMN } from "./column";

interface StackCardProps {
  /** Names the card for screen readers, and heads it while open. */
  label: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** The closed card's one line, after the chevron. */
  summary: ReactNode;
  /** Right-aligned inside the toggle, open or closed: a count, a runtime. */
  meta?: ReactNode;
  /** Controls beside the toggle, outside it so they don't toggle. */
  actions?: ReactNode;
  /** What opening shows, under the header. */
  children: ReactNode;
  /** Keeps what opening shows mounted while closed, so edits in progress survive. */
  keepMounted?: boolean;
}

/**
 * One card in the stack above a thread's composer (pinned widgets, processes, tasks): a bordered line
 * that opens upward into its list. The cards share this so the stack reads as one thing.
 */
export function StackCard({ label, open, onOpenChange, summary, meta, actions, children, keepMounted = false }: StackCardProps) {
  return (
    <section aria-label={label} className={cn(COLUMN, "pt-2")}>
      <div className="rounded-xl border">
        <div className="flex h-9 min-w-0 items-center">
          <button
            type="button"
            aria-expanded={open}
            onClick={() => onOpenChange(!open)}
            className="flex h-full min-w-0 flex-1 items-center gap-2.5 px-4 text-left text-sm"
          >
            <ChevronRight className={cn("size-3.5 shrink-0 text-muted-foreground transition-transform", open && "rotate-90")} />
            {open ? <span className="text-muted-foreground">{label}</span> : summary}
            {meta}
          </button>
          {actions}
        </div>
        {keepMounted ? <div hidden={!open}>{children}</div> : open && children}
      </div>
    </section>
  );
}

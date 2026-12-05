import { ChevronRight } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Collapse } from "@/components/Collapse";
import { cn } from "@/lib/utils";

interface ExpandableProps {
  /** The one-line summary. */
  header: ReactNode;
  /**
   * Shown at the row's right end, which it shares with the rest of the column's right-aligned meta.
   * The hover chevron follows the header, so it never holds this away from the edge.
   */
  meta?: ReactNode;
  /** Shown below when expanded; omit to render a static row. */
  body?: ReactNode;
  /** Set to control it from outside; otherwise the row keeps its own state. */
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
}

/** A single line that can open to show more, used for tool calls and thinking. */
export function Expandable({ header, meta, body, open: controlled, onOpenChange }: ExpandableProps) {
  const [own, setOwn] = useState(false);
  const open = controlled ?? own;
  const setOpen = (next: boolean) => {
    setOwn(next);
    onOpenChange?.(next);
  };
  const trailing = meta && <span className="ml-auto flex shrink-0 items-center gap-2.5">{meta}</span>;
  if (!body)
    return (
      <div className="group flex min-h-7 items-center gap-2.5 text-muted-foreground">
        {header}
        {trailing}
      </div>
    );

  return (
    <div>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="group flex min-h-7 w-full items-center gap-2.5 text-left text-muted-foreground hover:text-foreground"
      >
        {header}
        <ChevronRight className={cn("size-3.5 shrink-0 opacity-0 transition group-hover:opacity-100", open && "rotate-90 opacity-100")} />
        {trailing}
      </button>
      <Collapse open={open}>
        {/* Room above and below an opened body, so it doesn't run into the rows around it. Padding
            outside the guide line, so the line stays as long as the text. */}
        <div className="pt-1.5 pb-4">
          <div className="ml-[7px] border-l pl-4">{body}</div>
        </div>
      </Collapse>
    </div>
  );
}

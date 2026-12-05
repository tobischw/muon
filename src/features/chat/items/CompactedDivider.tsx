import { ChevronRight } from "lucide-react";
import { useState } from "react";
import { Collapse } from "@/components/Collapse";
import { cn } from "@/lib/utils";
import { compactionLabel, type Compaction } from "./compaction";
import { Markdown } from "./Markdown";

/** Where earlier context was summarized or old tool outputs cleared to fit the window; the summary opens below. */
export function CompactedDivider(compaction: Compaction) {
  const [open, setOpen] = useState(false);
  const { summary } = compaction;
  const label = compactionLabel(compaction);

  return (
    <div className="flex flex-col">
      <div className="flex items-center gap-3 text-xs text-muted-foreground">
        <span className="h-px flex-1 border-t border-dashed" />
        {summary ? (
          <button
            type="button"
            aria-expanded={open}
            onClick={() => setOpen(!open)}
            className="flex items-center gap-1 rounded px-1.5 py-0.5 hover:bg-accent hover:text-foreground"
          >
            {label}
            <ChevronRight className={cn("size-3 transition-transform", open && "rotate-90")} />
          </button>
        ) : (
          <span>{label}</span>
        )}
        <span className="h-px flex-1 border-t border-dashed" />
      </div>
      {summary && (
        <Collapse open={open}>
          <div className="mt-2 ml-[7px] border-l pl-4 text-muted-foreground [&_.markdown]:text-sm">
            <Markdown text={summary} />
          </div>
        </Collapse>
      )}
    </div>
  );
}
